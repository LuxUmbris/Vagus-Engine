use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use glam::{Mat4, Vec3};
use gltf::{
    accessor::{DataType, Dimensions, sparse::IndexType},
    mesh::{Mode, Semantic},
    texture::{MagFilter, MinFilter, WrappingMode},
};

use crate::{
    scene::project::model::resolve_project_file,
    texture::{Texture, TextureFilter},
};

use super::{
    AlphaMode, GltfAsset, GltfMaterial, GltfPrimitive, GltfTexture, GltfTextureBinding,
    InfluenceSet, LocalTransform, Node, Skin, WrapMode, animation::read_clip, is_path,
};

const MAX_RESOURCE_BYTES: usize = 128 * 1024 * 1024;

/// Import the default scene (or first scene if no default is named). URI
/// dependencies are local to the project root; no network or absolute paths.
pub fn load(root: &Path, path: &str) -> Result<GltfAsset> {
    load_inner(root, path).with_context(|| format!("loading glTF asset {path}"))
}

/// Lists project-relative buffer and image files needed alongside a glTF or GLB.
/// Embedded resources are omitted. The returned paths are not opened here.
pub fn external_dependencies(root: &Path, path: &str) -> Result<BTreeSet<PathBuf>> {
    let collect = || -> Result<BTreeSet<PathBuf>> {
        let bytes = read_file(&resolve_project_file(root, path, None)?)?;
        let (document, _) = read_document(path, &bytes)?;
        let buffers = document.buffers().filter_map(|buffer| match buffer.source() {
            gltf::buffer::Source::Uri(uri) => Some(uri),
            gltf::buffer::Source::Bin => None,
        });
        let images = document.images().filter_map(|image| match image.source() {
            gltf::image::Source::Uri { uri, .. } => Some(uri),
            gltf::image::Source::View { .. } => None,
        });
        buffers.chain(images).filter(|uri| !uri.starts_with("data:"))
            .map(|uri| dependency_path(path, uri).map(PathBuf::from))
            .collect()
    };
    collect().with_context(|| format!("collecting glTF dependencies for {path}"))
}

fn read_document<'a>(path: &str, bytes: &'a [u8]) -> Result<(gltf::Document, Option<&'a [u8]>)> {
    ensure!(is_path(path), "expected a .gltf or .glb asset");
    let is_glb = Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"));
    let (document, blob) = if is_glb {
        let (json, bin) = split_glb(bytes)?;
        (gltf::Gltf::from_slice(json)?.document, bin)
    } else {
        ensure!(!bytes.starts_with(b"glTF"), "expected JSON in .gltf file");
        (gltf::Gltf::from_slice(bytes)?.document, None)
    };
    ensure!(
        document.as_json().asset.version == "2.0",
        "expected glTF 2.0"
    );
    if let Some(extension) = document.extensions_required().next() {
        bail!("unsupported required glTF extension {extension}");
    }
    Ok((document, blob))
}

fn load_inner(root: &Path, path: &str) -> Result<GltfAsset> {
    let bytes = read_file(&resolve_project_file(root, path, None)?)?;
    let (document, blob) = read_document(path, &bytes)?;
    let mut blob = blob.map(<[u8]>::to_vec);
    drop(bytes);
    let buffers = document
        .buffers()
        .map(|buffer| {
            let bytes = match buffer.source() {
                gltf::buffer::Source::Bin => {
                    ensure!(
                        buffer.index() == 0,
                        "only the first glTF buffer can reference the GLB BIN chunk"
                    );
                    let mut bytes = blob.take().context("missing GLB BIN chunk")?;
                    ensure!(
                        bytes.len().saturating_sub(buffer.length()) <= 3,
                        "invalid GLB buffer byteLength"
                    );
                    bytes.truncate(buffer.length());
                    bytes
                }
                gltf::buffer::Source::Uri(uri) => dependency(root, path, uri)?.0,
            };
            ensure!(
                bytes.len() >= buffer.length(),
                "buffer {} is shorter than its byteLength",
                buffer.index()
            );
            Ok(bytes)
        })
        .collect::<Result<Vec<_>>>()?;
    validate_storage(&document, &buffers)?;

    let (nodes, children, node_order) = read_nodes(&document)?;
    let mut meshes = BTreeMap::<usize, std::ops::Range<usize>>::new();
    let mut primitives = Vec::new();
    let mut instances = Vec::new();
    let mut images = vec![None; document.images().len()];
    let mut materials = BTreeMap::new();
    let skins = document
        .skins()
        .map(|skin| read_skin(skin, &buffers))
        .collect::<Result<Vec<_>>>()?;
    let mut stack = if let Some(scene) = document
        .default_scene()
        .or_else(|| document.scenes().next())
    {
        scene.nodes().map(|node| node.index()).collect::<Vec<_>>()
    } else {
        node_order
            .iter()
            .copied()
            .filter(|&node| nodes[node].parent.is_none())
            .collect()
    };
    let gltf_nodes = document.nodes().collect::<Vec<_>>();
    ensure!(
        stack.iter().all(|&id| nodes[id].parent.is_none()),
        "glTF scene lists a child node as a root"
    );
    stack.reverse();
    let mut visited = vec![false; nodes.len()];
    let mut checked_skin_bindings = HashSet::new();
    while let Some(i) = stack.pop() {
        ensure!(
            !std::mem::replace(&mut visited[i], true),
            "duplicate glTF scene node {i}"
        );
        stack.extend(children[i].iter().rev());
        let Some(mesh) = gltf_nodes[i].mesh() else {
            continue;
        };
        let range = match meshes.entry(mesh.index()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut().clone(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let start = primitives.len();
                for primitive in mesh.primitives() {
                    let mat = primitive.material();
                    let material = match materials.entry(mat.index()) {
                        std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                        std::collections::btree_map::Entry::Vacant(entry) => {
                            entry.insert(read_material(mat, root, path, &buffers, &mut images)?)
                        }
                    };
                    let decoded =
                        read_primitive(&primitive, material, &buffers).with_context(|| {
                            format!("mesh {} primitive {}", mesh.index(), primitive.index())
                        })?;
                    primitives.push(decoded);
                }
                entry.insert(start..primitives.len()).clone()
            }
        };
        for p in range {
            if let Some(skin) = nodes[i].skin
                && checked_skin_bindings.insert((p, skin))
            {
                let joints = skins[skin].joints.len();
                ensure!(
                    !primitives[p].influences.is_empty(),
                    "skinned glTF primitive is missing JOINTS_0/WEIGHTS_0"
                );
                for set in &primitives[p].influences {
                    ensure!(
                        set.joints
                            .iter()
                            .flatten()
                            .all(|&joint| usize::from(joint) < joints),
                        "glTF joint index out of range for skin {skin}"
                    );
                }
            }
            instances.push((i, p));
        }
    }
    ensure!(
        !instances.is_empty(),
        "glTF scene contains no triangle primitives"
    );
    for &(node, _) in &instances {
        if let Some(skin) = nodes[node].skin {
            ensure!(
                skins[skin].joints.iter().all(|&joint| visited[joint]),
                "glTF skin references a joint outside the selected scene"
            );
        }
    }
    let clips = document
        .animations()
        .map(|clip| {
            let i = clip.index();
            read_clip(clip, &nodes, &buffers).with_context(|| format!("animation {i}"))
        })
        .collect::<Result<_>>()?;
    let mut asset = GltfAsset {
        primitives,
        instances,
        nodes,
        node_order,
        skins,
        clips,
        rest_bounds: (Vec3::ZERO, Vec3::ZERO),
    };
    let rest = asset.rest_pose()?;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for part in rest.primitives() {
        let positions = part.positions()?;
        for &index in part.primitive().triangles().iter().flatten() {
            let vertex = Vec3::from_array(positions[index]);
            min = min.min(vertex);
            max = max.max(vertex);
        }
    }
    asset.rest_bounds = (min, max);
    Ok(asset)
}

// glTF 2.0 GLB: 12-byte header, then little-endian length/type chunk headers.
// JSON must come first; the optional BIN is second. Unrecognized chunks are ignored.
fn split_glb(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>)> {
    let read_u32 = |s: &[u8]| u32::from_le_bytes(s.try_into().expect("four-byte field"));
    ensure!(
        bytes.len() >= 12 && &bytes[..4] == b"glTF",
        "invalid GLB header"
    );
    ensure!(read_u32(&bytes[4..8]) == 2, "expected GLB version 2");
    ensure!(
        read_u32(&bytes[8..12]) as usize == bytes.len(),
        "GLB length does not match file length"
    );
    let mut remaining = &bytes[12..];
    let mut json = None;
    let mut bin = None;
    let mut index = 0;
    while !remaining.is_empty() {
        let (header, rest) = remaining
            .split_at_checked(8)
            .context("truncated GLB chunk header")?;
        let len = read_u32(&header[..4]) as usize;
        ensure!(len % 4 == 0, "GLB chunk is not 4-byte aligned");
        let (chunk, tail) = rest
            .split_at_checked(len)
            .context("truncated GLB chunk payload")?;
        match &header[4..] {
            b"JSON" if index == 0 => json = Some(chunk),
            b"BIN\0" if index == 1 => bin = Some(chunk),
            b"JSON" | b"BIN\0" => bail!("invalid GLB chunk order"),
            _ => {}
        }
        remaining = tail;
        index += 1;
    }
    Ok((json.context("missing first GLB JSON chunk")?, bin))
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((MAX_RESOURCE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_RESOURCE_BYTES,
        "glTF resource exceeds 128 MiB: {}",
        path.display()
    );
    Ok(bytes)
}

fn dependency<'a>(root: &Path, asset: &str, uri: &'a str) -> Result<(Vec<u8>, Option<&'a str>)> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (header, payload) = data.split_once(',').context("invalid glTF data URI")?;
        let mime = header
            .strip_suffix(";base64")
            .context("expected a base64 glTF data URI")?;
        // URI escaping is independent of the base64 encoding. glTF commonly
        // leaves padding and slashes unescaped but percent-encoded forms work too.
        let payload = urlencoding::decode(payload).context("invalid glTF data URI escape")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(payload.as_bytes())
            .context("invalid base64 glTF resource")?;
        ensure!(
            bytes.len() <= MAX_RESOURCE_BYTES,
            "embedded glTF resource exceeds 128 MiB"
        );
        return Ok((bytes, Some(mime)));
    }
    let file = resolve_project_file(root, &dependency_path(asset, uri)?, None)?;
    Ok((read_file(&file)?, None))
}

fn dependency_path(asset: &str, uri: &str) -> Result<String> {
    ensure!(
        !uri.contains(['?', '#']),
        "expected a local glTF project dependency URI"
    );
    let decoded = urlencoding::decode(uri).context("invalid glTF dependency URI escape")?;
    ensure!(
        !decoded.is_empty() && !decoded.starts_with('/') && !decoded.contains(['\\', ':', '\0']),
        "expected a relative glTF project dependency URI"
    );
    let mut components: Vec<&str> = asset
        .rsplit_once('/')
        .map_or(Vec::new(), |(parent, _)| parent.split('/').collect());
    for segment in decoded.split('/') {
        match segment {
            ".." => {
                components
                    .pop()
                    .context("glTF resource escapes project root")?;
            }
            "." => {}
            "" => bail!("empty glTF project dependency URI component"),
            name => components.push(name),
        }
    }
    let path = components.join("/");
    crate::scene::project::model::validate_relative(&path, None)?;
    Ok(path)
}

fn view_bytes<'a>(view: gltf::buffer::View<'_>, buffers: &'a [Vec<u8>]) -> Result<&'a [u8]> {
    let start = view.offset();
    let end = start
        .checked_add(view.length())
        .context("glTF bufferView range overflow")?;
    ensure!(
        end <= view.buffer().length(),
        "glTF bufferView {} is outside its declared buffer",
        view.index()
    );
    buffers[view.buffer().index()]
        .get(start..end)
        .context("glTF bufferView exceeds buffer storage")
}

fn validate_elements(
    offset: usize,
    count: usize,
    stride: usize,
    size: usize,
    available: usize,
) -> Result<()> {
    ensure!(
        count > 0 && stride >= size,
        "invalid glTF accessor count or stride"
    );
    let end = (count - 1)
        .checked_mul(stride)
        .and_then(|n| offset.checked_add(n))
        .and_then(|n| n.checked_add(size));
    ensure!(
        end.is_some_and(|end| end <= available),
        "glTF accessor exceeds its bufferView"
    );
    Ok(())
}

// gltf's typed readers are intended for validated files. In particular they do
// not validate byte ranges, sparse element indices, or count/stride arithmetic.
fn validate_storage(document: &gltf::Document, buffers: &[Vec<u8>]) -> Result<()> {
    for view in document.views() {
        view_bytes(view, buffers)?;
    }
    for accessor in document.accessors() {
        let count = accessor.count();
        let size = accessor.size();
        ensure!(
            count
                .checked_mul(size)
                .is_some_and(|bytes| bytes > 0 && bytes <= MAX_RESOURCE_BYTES),
            "invalid or oversized glTF accessor {}",
            accessor.index()
        );
        if let Some(view) = accessor.view() {
            validate_elements(
                accessor.offset(),
                count,
                view.stride().unwrap_or(size),
                size,
                view.length(),
            )?;
        }
        if let Some(sparse) = accessor.sparse() {
            let entries = sparse.count();
            ensure!(entries <= count, "glTF sparse count exceeds accessor count");
            let indices = sparse.indices();
            let element = indices.index_type();
            let step = element.size();
            let view = indices.view();
            let bytes = view_bytes(view.clone(), buffers)?;
            ensure!(
                view.stride().is_none(),
                "interleaved glTF sparse indices are not supported"
            );
            validate_elements(indices.offset(), entries, step, step, bytes.len())?;
            let mut previous = None;
            for bytes in bytes[indices.offset()..].chunks_exact(step).take(entries) {
                let i = match element {
                    IndexType::U8 => u32::from(bytes[0]),
                    IndexType::U16 => u32::from(u16::from_le_bytes([bytes[0], bytes[1]])),
                    IndexType::U32 => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
                } as usize;
                ensure!(
                    i < count && previous.is_none_or(|p| p < i),
                    "glTF sparse indices must be strictly increasing and in range"
                );
                previous = Some(i);
            }
            let values = sparse.values();
            ensure!(
                values.view().stride().is_none(),
                "interleaved glTF sparse values are not supported"
            );
            validate_elements(values.offset(), entries, size, size, values.view().length())?;
        }
    }
    Ok(())
}

fn read_nodes(document: &gltf::Document) -> Result<(Vec<Node>, Vec<Vec<usize>>, Vec<usize>)> {
    let mut nodes = Vec::new();
    let mut children = Vec::new();
    for node in document.nodes() {
        nodes.push(Node {
            parent: None,
            rest: LocalTransform::read(node.transform())?,
            skin: node.skin().map(|skin| skin.index()),
        });
        children.push(
            node.children()
                .map(|child| child.index())
                .collect::<Vec<_>>(),
        );
    }
    for (i, children) in children.iter().enumerate() {
        for &child in children {
            ensure!(
                nodes[child].parent.replace(i).is_none(),
                "glTF node {child} has more than one parent"
            );
        }
    }
    let mut ready = nodes
        .iter()
        .enumerate()
        .filter_map(|(id, node)| node.parent.is_none().then_some(id))
        .collect::<VecDeque<_>>();
    let mut order = Vec::new();
    while let Some(node) = ready.pop_front() {
        order.push(node);
        ready.extend(children[node].iter().copied());
    }
    ensure!(order.len() == nodes.len(), "cyclic glTF node hierarchy");
    Ok((nodes, children, order))
}

fn read_skin(skin: gltf::Skin<'_>, buffers: &[Vec<u8>]) -> Result<Skin> {
    let joints = skin.joints().map(|node| node.index()).collect::<Vec<_>>();
    ensure!(
        !joints.is_empty() && joints.iter().collect::<HashSet<_>>().len() == joints.len(),
        "invalid glTF skin joint list"
    );
    let inverse_bind = if let Some(accessor) = skin.inverse_bind_matrices() {
        expect_accessor(&accessor, Dimensions::Mat4, &[DataType::F32], false)?;
        ensure!(
            accessor.count() >= joints.len(),
            "glTF inverse bind matrix count is smaller than joint count"
        );
        let reader = skin.reader(|buffer| Some(&buffers[buffer.index()]));
        reader
            .read_inverse_bind_matrices()
            .context("invalid glTF inverse bind matrix accessor")?
            .take(joints.len())
            .map(|matrix| {
                let m = Mat4::from_cols_array_2d(&matrix);
                ensure!(
                    m.is_finite()
                        && matrix[0][3] == 0.
                        && matrix[1][3] == 0.
                        && matrix[2][3] == 0.
                        && matrix[3][3] == 1.,
                    "invalid glTF inverse bind matrix"
                );
                Ok(m)
            })
            .collect::<Result<_>>()?
    } else {
        vec![Mat4::IDENTITY; joints.len()]
    };
    Ok(Skin {
        joints,
        inverse_bind,
    })
}

fn expect_accessor(
    a: &gltf::Accessor<'_>,
    kind: Dimensions,
    types: &[DataType],
    normalized_integer: bool,
) -> Result<()> {
    let data_type = a.data_type();
    ensure!(
        a.dimensions() == kind
            && types.contains(&data_type)
            && a.normalized() == (normalized_integer && data_type != DataType::F32),
        "invalid glTF attribute accessor {} format",
        a.index()
    );
    Ok(())
}

fn read_primitive(
    primitive: &gltf::Primitive<'_>,
    material: &GltfMaterial,
    buffers: &[Vec<u8>],
) -> Result<GltfPrimitive> {
    ensure!(
        primitive.morph_targets().next().is_none(),
        "glTF morph targets are not supported"
    );
    let get = |semantic| {
        primitive
            .get(&semantic)
            .context("missing glTF vertex attribute")
    };
    expect_accessor(
        &get(Semantic::Positions)?,
        Dimensions::Vec3,
        &[DataType::F32],
        false,
    )?;
    let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
    let vertices = reader
        .read_positions()
        .context("invalid glTF position storage")?
        .map(Vec3::from_array)
        .collect::<Vec<_>>();
    ensure!(
        vertices.iter().all(|v| v.is_finite()),
        "non-finite glTF position"
    );
    let indices = if let Some(accessor) = primitive.indices() {
        expect_accessor(
            &accessor,
            Dimensions::Scalar,
            &[DataType::U8, DataType::U16, DataType::U32],
            false,
        )?;
        reader
            .read_indices()
            .context("invalid glTF index storage")?
            .into_u32()
            .map(|v| v as usize)
            .collect::<Vec<_>>()
    } else {
        (0..vertices.len()).collect()
    };
    ensure!(
        indices.iter().all(|&i| i < vertices.len()),
        "glTF vertex index out of range"
    );
    let triangles = match primitive.mode() {
        Mode::Triangles => {
            ensure!(
                indices.len() % 3 == 0,
                "glTF triangle indices must come in triples"
            );
            indices
                .chunks_exact(3)
                .map(|t| [t[0], t[1], t[2]])
                .collect::<Vec<_>>()
        }
        Mode::TriangleStrip => indices
            .windows(3)
            .enumerate()
            .map(|(i, t)| {
                if i % 2 == 0 {
                    [t[0], t[1], t[2]]
                } else {
                    [t[1], t[0], t[2]]
                }
            })
            .collect(),
        Mode::TriangleFan => indices
            .get(1..)
            .unwrap_or_default()
            .windows(2)
            .map(|t| [indices[0], t[0], t[1]])
            .collect(),
        _ => bail!("unsupported non-triangle glTF primitive mode"),
    };
    ensure!(
        !triangles.is_empty(),
        "glTF primitive contains no triangles"
    );
    let mut uv_sets = BTreeMap::new();
    let mut skin_sets = BTreeSet::new();
    const FLOAT_OR_NORMALIZED: &[DataType] = &[DataType::F32, DataType::U8, DataType::U16];
    for (semantic, accessor) in primitive.attributes() {
        match semantic {
            Semantic::TexCoords(set) => {
                expect_accessor(&accessor, Dimensions::Vec2, FLOAT_OR_NORMALIZED, true)?;
                let uvs = reader
                    .read_tex_coords(set)
                    .context("invalid glTF UV storage")?
                    .into_f32()
                    .collect::<Vec<_>>();
                ensure!(
                    uvs.len() == vertices.len()
                        && uvs.iter().flatten().all(|value| value.is_finite()),
                    "invalid glTF UV values"
                );
                uv_sets.insert(set, uvs);
            }
            Semantic::Joints(set) | Semantic::Weights(set) => {
                skin_sets.insert(set);
            }
            _ => {}
        }
    }
    if let Some(binding) = &material.base_color_texture {
        ensure!(
            uv_sets.contains_key(&binding.tex_coord),
            "glTF material references missing TEXCOORD_{}",
            binding.tex_coord
        );
    }
    let mut influences = Vec::new();
    for (i, set) in skin_sets.into_iter().enumerate() {
        ensure!(
            i == set as usize,
            "glTF joint/weight sets must be consecutive from zero"
        );
        expect_accessor(
            &get(Semantic::Joints(set))?,
            Dimensions::Vec4,
            &[DataType::U8, DataType::U16],
            false,
        )?;
        expect_accessor(
            &get(Semantic::Weights(set))?,
            Dimensions::Vec4,
            FLOAT_OR_NORMALIZED,
            true,
        )?;
        let joints = reader
            .read_joints(set)
            .context("invalid glTF joint storage")?
            .into_u16()
            .collect::<Vec<_>>();
        let weights = reader
            .read_weights(set)
            .context("invalid glTF weight storage")?
            .into_f32()
            .collect::<Vec<_>>();
        ensure!(
            joints.len() == vertices.len()
                && weights.len() == vertices.len()
                && weights.iter().flatten().all(|w| (0.0..=1.0).contains(w)),
            "invalid glTF vertex influences"
        );
        influences.push(InfluenceSet { joints, weights });
    }
    if !influences.is_empty() {
        for i in 0..vertices.len() {
            let sum = influences
                .iter()
                .flat_map(|set| set.weights[i])
                .sum::<f32>();
            ensure!(sum > 0., "all glTF vertex weights are zero at vertex {i}");
            for set in &mut influences {
                set.weights[i] = set.weights[i].map(|weight| weight / sum);
            }
        }
    }
    Ok(GltfPrimitive {
        vertices,
        triangles,
        uv_sets,
        material: material.clone(),
        influences,
    })
}

fn read_material(
    material: gltf::Material<'_>,
    root: &Path,
    path: &str,
    buffers: &[Vec<u8>],
    images: &mut [Option<Texture>],
) -> Result<GltfMaterial> {
    let pbr = material.pbr_metallic_roughness();
    let base_color_factor = pbr.base_color_factor();
    let metallic_factor = pbr.metallic_factor();
    let roughness_factor = pbr.roughness_factor();
    let emissive_factor = material.emissive_factor();
    ensure!(
        base_color_factor
            .into_iter()
            .chain([metallic_factor, roughness_factor])
            .chain(emissive_factor)
            .all(|x| (0.0..=1.0).contains(&x)),
        "invalid glTF material factors"
    );
    let base_color_texture = pbr
        .base_color_texture()
        .map(|binding| {
            let texture = binding.texture();
            let source = texture.source();
            let entry = &mut images[source.index()];
            if entry.is_none() {
                *entry = Some(read_image(source, root, path, buffers)?);
            }
            let sampler = texture.sampler();
            let wrap = |value| match value {
                WrappingMode::ClampToEdge => WrapMode::ClampToEdge,
                WrappingMode::Repeat => WrapMode::Repeat,
                WrappingMode::MirroredRepeat => WrapMode::MirroredRepeat,
            };
            Ok::<_, anyhow::Error>(GltfTextureBinding {
                tex_coord: binding.tex_coord(),
                texture: GltfTexture {
                    image: entry.as_ref().unwrap().clone(),
                    wrap_s: wrap(sampler.wrap_s()),
                    wrap_t: wrap(sampler.wrap_t()),
                    mag_filter: if sampler.mag_filter() == Some(MagFilter::Nearest) {
                        TextureFilter::Nearest
                    } else {
                        TextureFilter::Linear
                    },
                    min_filter: if matches!(
                        sampler.min_filter(),
                        Some(
                            MinFilter::Nearest
                                | MinFilter::NearestMipmapNearest
                                | MinFilter::NearestMipmapLinear
                        )
                    ) {
                        TextureFilter::Nearest
                    } else {
                        TextureFilter::Linear
                    },
                },
            })
        })
        .transpose()?;
    let alpha_mode = match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
        gltf::material::AlphaMode::Mask => {
            let cutoff = material.alpha_cutoff().unwrap_or(0.5);
            ensure!(
                cutoff.is_finite() && cutoff >= 0.0,
                "invalid glTF alpha cutoff"
            );
            AlphaMode::Mask { cutoff }
        }
        gltf::material::AlphaMode::Blend => AlphaMode::Blend,
    };
    Ok(GltfMaterial {
        name: material.name().map(str::to_owned),
        base_color_factor,
        base_color_texture,
        metallic_factor,
        roughness_factor,
        emissive_factor,
        alpha_mode,
        double_sided: material.double_sided(),
    })
}

fn read_image(
    source: gltf::Image<'_>,
    root: &Path,
    path: &str,
    buffers: &[Vec<u8>],
) -> Result<Texture> {
    let bytes;
    let (data, mime) = match source.source() {
        gltf::image::Source::View { view, mime_type } => {
            (view_bytes(view, buffers)?, Some(mime_type))
        }
        gltf::image::Source::Uri { uri, mime_type } => {
            let (decoded, embedded_mime) = dependency(root, path, uri)?;
            bytes = decoded;
            (bytes.as_slice(), mime_type.or(embedded_mime))
        }
    };
    let format = match mime {
        Some("image/png") => image::ImageFormat::Png,
        Some("image/jpeg") => image::ImageFormat::Jpeg,
        Some(mime) => bail!("unsupported glTF image MIME type {mime}"),
        None => image::guess_format(data)?,
    };
    ensure!(
        matches!(format, image::ImageFormat::Jpeg | image::ImageFormat::Png),
        "glTF image must be PNG or JPEG"
    );
    let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let image = reader
        .decode()
        .with_context(|| format!("decoding glTF image {}", source.index()))?
        .into_rgba8();
    Texture::from_rgba8(image.width(), image.height(), image.as_raw()).map_err(anyhow::Error::msg)
}
