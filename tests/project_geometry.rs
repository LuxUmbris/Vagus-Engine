#![cfg(feature = "project-runtime")]

use std::fs;

use vagus::scene::project::{
    Entity,
    geometry::{GeometryAssets, load_material, load_mesh},
};

#[test]
fn imported_obj_preserves_face_winding_and_fits_entity_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("panel.obj"),
        "# Offset quad with negative, separate position/UV/normal indices\n\
         v 2 2 3\nv 6 2 3\nv 6 4 3\nv 2 4 3\n\
         vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
         f -4/1/1 -3/2/1 -2/3/1 -1/4/1 # panel\n",
    )
    .unwrap();

    let mesh = load_mesh(dir.path(), "panel.obj").unwrap();
    let triangles: Vec<_> = mesh.triangles([8., 2., 4.]).collect();
    assert_eq!(triangles.len(), 2);
    assert_eq!(triangles[0], [[-4., -1., 0.], [4., -1., 0.], [4., 1., 0.]]);
    assert_eq!(triangles[1], [[-4., -1., 0.], [4., 1., 0.], [-4., 1., 0.]]);
}

#[test]
fn assigned_material_tints_entity_rgba_and_sets_ambient_lighting() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("paint.vmat"),
        "base_color = [200, 40, 80, 128]\nambient = 0.75\n",
    )
    .unwrap();
    let mut assets = GeometryAssets::new(dir.path());
    let mut entity = Entity {
        color: [128, 255, 64, 128],
        ..Entity::default()
    };

    let default = assets.material_for(&entity).unwrap();
    assert_eq!(default.color, entity.color);
    assert_eq!(default.ambient, 0.36);

    entity
        .properties
        .insert("material".into(), "paint.vmat".into());
    let material = assets.material_for(&entity).unwrap();
    assert_eq!(material.color, [100, 40, 20, 64]);
    assert_eq!(material.ambient, 0.75);
}

#[test]
fn malformed_asset_files_are_rejected_with_context() {
    let dir = tempfile::tempdir().unwrap();
    for (name, face) in [
        ("position", "1 2 4"),
        ("relative", "-4 -2 -1"),
        ("zero", "0 2 3"),
        ("uv", "1/1 2 3"),
        ("normal", "1//1 2 3"),
    ] {
        let path = format!("{name}.obj");
        fs::write(
            dir.path().join(&path),
            format!("v 0 0 0\nv 1 0 0\nv 0 1 0\nf {face}\n"),
        )
        .unwrap();
        let error = format!("{:#}", load_mesh(dir.path(), &path).unwrap_err());
        assert!(
            error.contains(&path) && error.contains("OBJ line 4") && error.contains("out of range"),
            "{error}"
        );
    }
    assert!(load_mesh(dir.path(), "../position.obj").is_err());

    fs::write(dir.path().join("bad.toml"), "ambient = nan\n").unwrap();
    let error = format!("{:#}", load_material(dir.path(), "bad.toml").unwrap_err());
    assert!(
        error.contains("bad.toml") && error.contains("ambient"),
        "{error}"
    );
}
