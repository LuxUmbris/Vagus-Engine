//! VESF (Vagus Engine Scene Format), a versioned binary scene and map container.

use std::{fs, path::Path};

const MAGIC: &[u8; 4] = b"VESF";
const VERSION: u16 = 2;
const HEADER_SIZE: usize = 28;
const MAX_GRID_CELLS: u64 = 1_048_576;
const MAX_ENTITIES: usize = 100_000;
const MAX_TILE_LAYERS: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum VesfKind {
    Scene2D = 0,
    Scene3D = 1,
    Map2D = 2,
    Map3D = 3,
    Tilemap2D = 4,
}

impl TryFrom<u8> for VesfKind {
    type Error = String;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Scene2D),
            1 => Ok(Self::Scene3D),
            2 => Ok(Self::Map2D),
            3 => Ok(Self::Map3D),
            4 => Ok(Self::Tilemap2D),
            _ => Err(format!("unsupported VESF scene kind {value}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VesfEntity {
    pub name: String,
    pub position: [f32; 3],
    pub size: [f32; 3],
    pub color: [u8; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct VesfTileLayer {
    pub name: String,
    pub visible: bool,
    pub tiles: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VesfDocument {
    pub kind: VesfKind,
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub tiles: Vec<u16>,
    /// Additional tile layers; `tiles` remains the base layer for compatibility.
    pub layers: Vec<VesfTileLayer>,
    /// One byte per cell; nonzero values mark solid hitboxes.
    pub hitboxes: Vec<u8>,
    /// Project-relative PNG paths indexed by tile ID.
    pub tile_textures: Vec<Option<String>>,
    pub entities: Vec<VesfEntity>,
}

impl VesfDocument {
    pub fn new(kind: VesfKind, width: u32, height: u32, tile_size: u32) -> Result<Self, String> {
        let tile_count = validate_dimensions(kind, width, height, tile_size)?;
        let mut tiles = Vec::new();
        tiles
            .try_reserve_exact(tile_count)
            .map_err(|error| format!("could not allocate VESF tilemap: {error}"))?;
        tiles.resize(tile_count, 0);
        Ok(Self {
            kind,
            width,
            height,
            tile_size,
            tiles,
            layers: Vec::new(),
            hitboxes: vec![0; tile_count],
            tile_textures: Vec::new(),
            entities: Vec::new(),
        })
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let tile_bytes = self
            .tiles
            .len()
            .checked_mul(2)
            .ok_or_else(|| "VESF tile data size overflow".to_owned())?;
        let mut capacity = HEADER_SIZE
            .checked_add(tile_bytes)
            .ok_or_else(|| "VESF file size overflow".to_owned())?;
        capacity = capacity
            .checked_add(2)
            .ok_or_else(|| "VESF file size overflow".to_owned())?;
        for layer in &self.layers {
            let layer_bytes = layer
                .tiles
                .len()
                .checked_mul(2)
                .and_then(|tiles| tiles.checked_add(layer.name.len() + 7))
                .ok_or_else(|| "VESF file size overflow".to_owned())?;
            capacity = capacity
                .checked_add(layer_bytes)
                .ok_or_else(|| "VESF file size overflow".to_owned())?;
        }
        capacity = capacity
            .checked_add(4 + self.hitboxes.len() + 4)
            .ok_or_else(|| "VESF file size overflow".to_owned())?;
        for path in self.tile_textures.iter().flatten() {
            capacity = capacity
                .checked_add(path.len() + 4)
                .ok_or_else(|| "VESF file size overflow".to_owned())?;
        }
        for entity in &self.entities {
            capacity = capacity
                .checked_add(30 + entity.name.len())
                .ok_or_else(|| "VESF file size overflow".to_owned())?;
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(capacity)
            .map_err(|error| format!("could not allocate VESF data: {error}"))?;
        bytes.extend_from_slice(MAGIC);
        push_u16(&mut bytes, VERSION);
        bytes.push(self.kind as u8);
        bytes.push(0);
        push_u32(&mut bytes, self.width);
        push_u32(&mut bytes, self.height);
        push_u32(&mut bytes, self.tile_size);
        push_u32(&mut bytes, self.tiles.len() as u32);
        push_u32(&mut bytes, self.entities.len() as u32);
        for tile in &self.tiles {
            push_u16(&mut bytes, *tile);
        }
        push_u16(&mut bytes, self.layers.len() as u16);
        for layer in &self.layers {
            push_u16(&mut bytes, layer.name.len() as u16);
            bytes.extend_from_slice(layer.name.as_bytes());
            bytes.push(u8::from(layer.visible));
            push_u32(&mut bytes, layer.tiles.len() as u32);
            for tile in &layer.tiles {
                push_u16(&mut bytes, *tile);
            }
        }
        push_u32(&mut bytes, self.hitboxes.len() as u32);
        bytes.extend_from_slice(&self.hitboxes);
        let texture_count = self
            .tile_textures
            .iter()
            .filter(|path| path.is_some())
            .count();
        push_u32(&mut bytes, texture_count as u32);
        for (tile, path) in self.tile_textures.iter().enumerate() {
            if let Some(path) = path {
                push_u16(&mut bytes, tile as u16);
                push_u16(&mut bytes, path.len() as u16);
                bytes.extend_from_slice(path.as_bytes());
            }
        }
        for entity in &self.entities {
            push_u16(&mut bytes, entity.name.len() as u16);
            bytes.extend_from_slice(entity.name.as_bytes());
            for value in entity.position.iter().chain(&entity.size) {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&entity.color);
        }
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < HEADER_SIZE {
            return Err("truncated VESF header".into());
        }
        if &bytes[..4] != MAGIC {
            return Err("invalid VESF magic".into());
        }
        let mut cursor = Cursor::new(bytes, 4);
        let version = cursor.u16()?;
        if !(1..=VERSION).contains(&version) {
            return Err(format!("unsupported VESF version {version}"));
        }
        let kind = VesfKind::try_from(cursor.byte()?)?;
        if cursor.byte()? != 0 {
            return Err("unsupported VESF header flags".into());
        }
        let width = cursor.u32()?;
        let height = cursor.u32()?;
        let tile_size = cursor.u32()?;
        let tile_count = cursor.u32()? as usize;
        let entity_count = cursor.u32()? as usize;
        let expected_tiles = validate_dimensions(kind, width, height, tile_size)?;
        if tile_count != expected_tiles {
            return Err(format!(
                "VESF contains {tile_count} tiles; expected {expected_tiles}"
            ));
        }
        if entity_count > MAX_ENTITIES {
            return Err(format!("VESF entity count exceeds {MAX_ENTITIES}"));
        }
        let mut tiles = Vec::new();
        tiles
            .try_reserve_exact(tile_count)
            .map_err(|error| format!("could not allocate VESF tilemap: {error}"))?;
        for _ in 0..tile_count {
            tiles.push(cursor.u16()?);
        }
        let mut layers = Vec::new();
        let mut hitboxes = vec![0; expected_tiles];
        let mut tile_textures = Vec::new();
        if version >= 2 {
            let layer_count = usize::from(cursor.u16()?);
            if layer_count > MAX_TILE_LAYERS {
                return Err(format!("VESF tile layer count exceeds {MAX_TILE_LAYERS}"));
            }
            layers
                .try_reserve_exact(layer_count)
                .map_err(|error| format!("could not allocate VESF tile layers: {error}"))?;
            for _ in 0..layer_count {
                let name_len = usize::from(cursor.u16()?);
                let name = std::str::from_utf8(cursor.take(name_len)?)
                    .map_err(|error| format!("VESF tile layer name is not UTF-8: {error}"))?
                    .to_owned();
                let visible = match cursor.byte()? {
                    0 => false,
                    1 => true,
                    _ => return Err("invalid VESF tile layer visibility flag".into()),
                };
                let layer_tile_count = usize::try_from(cursor.u32()?)
                    .map_err(|_| "VESF tile layer count does not fit address space")?;
                if layer_tile_count != expected_tiles {
                    return Err(format!(
                        "VESF tile layer contains {layer_tile_count} tiles; expected {expected_tiles}"
                    ));
                }
                let mut layer_tiles = Vec::new();
                layer_tiles
                    .try_reserve_exact(layer_tile_count)
                    .map_err(|error| format!("could not allocate VESF tile data: {error}"))?;
                for _ in 0..layer_tile_count {
                    layer_tiles.push(cursor.u16()?);
                }
                layers.push(VesfTileLayer {
                    name,
                    visible,
                    tiles: layer_tiles,
                });
            }
            let hitbox_count = usize::try_from(cursor.u32()?)
                .map_err(|_| "VESF hitbox count does not fit address space")?;
            if hitbox_count != expected_tiles {
                return Err(format!(
                    "VESF contains {hitbox_count} hitboxes; expected {expected_tiles}"
                ));
            }
            hitboxes = cursor.take(hitbox_count)?.to_vec();
            let texture_count = usize::try_from(cursor.u32()?)
                .map_err(|_| "VESF texture count does not fit address space")?;
            if texture_count > usize::from(u16::MAX) + 1 {
                return Err("VESF tile texture count exceeds the tile ID range".into());
            }
            for _ in 0..texture_count {
                let tile = usize::from(cursor.u16()?);
                let path_len = usize::from(cursor.u16()?);
                let path = std::str::from_utf8(cursor.take(path_len)?)
                    .map_err(|error| format!("VESF tile texture path is not UTF-8: {error}"))?
                    .to_owned();
                if tile_textures.len() <= tile {
                    tile_textures.resize(tile + 1, None);
                }
                if tile_textures[tile].replace(path).is_some() {
                    return Err("VESF contains duplicate tile texture IDs".into());
                }
            }
        }
        let mut entities = Vec::new();
        entities
            .try_reserve_exact(entity_count)
            .map_err(|error| format!("could not allocate VESF entities: {error}"))?;
        for _ in 0..entity_count {
            let name_len = cursor.u16()? as usize;
            let name = std::str::from_utf8(cursor.take(name_len)?)
                .map_err(|error| format!("VESF entity name is not UTF-8: {error}"))?
                .to_owned();
            let mut position = [0.0; 3];
            let mut size = [0.0; 3];
            for value in position.iter_mut().chain(&mut size) {
                *value = f32::from_le_bytes(cursor.array()?);
            }
            let color = cursor.array()?;
            entities.push(VesfEntity {
                name,
                position,
                size,
                color,
            });
        }
        if cursor.offset != bytes.len() {
            return Err("VESF file contains trailing bytes".into());
        }
        let document = Self {
            kind,
            width,
            height,
            tile_size,
            tiles,
            layers,
            hitboxes,
            tile_textures,
            entities,
        };
        document.validate()?;
        Ok(document)
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let bytes = self.encode()?;
        fs::write(path, bytes)
            .map_err(|error| format!("could not write VESF file {}: {error}", path.display()))
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let bytes = fs::read(path)
            .map_err(|error| format!("could not read VESF file {}: {error}", path.display()))?;
        Self::decode(&bytes)
            .map_err(|error| format!("invalid VESF file {}: {error}", path.display()))
    }

    fn validate(&self) -> Result<(), String> {
        let tile_count = validate_dimensions(self.kind, self.width, self.height, self.tile_size)?;
        if self.tiles.len() != tile_count {
            return Err(format!(
                "VESF contains {} tiles; expected {tile_count}",
                self.tiles.len()
            ));
        }
        if self.layers.len() > MAX_TILE_LAYERS {
            return Err(format!("VESF tile layer count exceeds {MAX_TILE_LAYERS}"));
        }
        if self.kind == VesfKind::Tilemap2D {
            if self.hitboxes.len() != tile_count {
                return Err(format!(
                    "VESF contains {} hitboxes; expected {tile_count}",
                    self.hitboxes.len()
                ));
            }
            for layer in &self.layers {
                if layer.name.trim().is_empty() || layer.name.len() > u16::MAX as usize {
                    return Err(
                        "VESF tile layer names must be between 1 and 65535 UTF-8 bytes".into(),
                    );
                }
                if layer.tiles.len() != tile_count {
                    return Err(format!(
                        "VESF tile layer contains {} tiles; expected {tile_count}",
                        layer.tiles.len()
                    ));
                }
            }
            if self.tile_textures.len() > usize::from(u16::MAX) + 1 {
                return Err("VESF tile texture count exceeds the tile ID range".into());
            }
            for texture in self.tile_textures.iter().flatten() {
                let path = Path::new(texture);
                if texture.len() > u16::MAX as usize
                    || path.as_os_str().is_empty()
                    || path.is_absolute()
                    || path
                        .components()
                        .any(|part| !matches!(part, std::path::Component::Normal(_)))
                    || !path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
                {
                    return Err("VESF tile textures must be project-relative PNG paths".into());
                }
            }
        } else if !self.layers.is_empty()
            || !self.hitboxes.is_empty()
            || !self.tile_textures.is_empty()
        {
            return Err("only VESF tilemaps can contain tile layers, hitboxes, or textures".into());
        }
        if self.entities.len() > MAX_ENTITIES {
            return Err(format!("VESF entity count exceeds {MAX_ENTITIES}"));
        }
        for entity in &self.entities {
            if entity.name.is_empty() || entity.name.len() > u16::MAX as usize {
                return Err("VESF entity names must be between 1 and 65535 UTF-8 bytes".into());
            }
            if entity
                .position
                .iter()
                .chain(&entity.size)
                .any(|value| !value.is_finite())
            {
                return Err(format!(
                    "VESF entity {:?} has a non-finite transform",
                    entity.name
                ));
            }
        }
        Ok(())
    }
}

fn validate_dimensions(
    kind: VesfKind,
    width: u32,
    height: u32,
    tile_size: u32,
) -> Result<usize, String> {
    if width == 0 || height == 0 || tile_size == 0 {
        return Err("VESF dimensions and tile size must be positive".into());
    }
    if tile_size > 4096 {
        return Err("VESF tile size exceeds 4096".into());
    }
    let cells = u64::from(width) * u64::from(height);
    if cells > MAX_GRID_CELLS {
        return Err(format!("VESF grid exceeds {MAX_GRID_CELLS} cells"));
    }
    if kind == VesfKind::Tilemap2D {
        usize::try_from(cells).map_err(|_| "VESF grid does not fit address space".into())
    } else {
        Ok(0)
    }
}

fn push_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8], offset: usize) -> Self {
        Self { bytes, offset }
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or_else(|| "VESF offset overflow".to_owned())?;
        let value = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(|| "truncated VESF data".to_owned())?;
        self.offset = end;
        Ok(value)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        self.take(N)?
            .try_into()
            .map_err(|_| "truncated VESF data".into())
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.array()?))
    }
}
