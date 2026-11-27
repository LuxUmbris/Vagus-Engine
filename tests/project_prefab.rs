#![cfg(feature = "project-runtime")]

use std::collections::BTreeMap;

use serde_json::json;
use vagus::scene::project::{EntityKind, Mode, Prefab, PrefabOverride, Scene};

#[test]
fn subtree_round_trips_and_instances_are_independent() {
    let mut source = Scene::new(Mode::D3);
    let outside = source.spawn("Outside");
    let child = source.spawn("Child");
    let root = source.spawn("Root");
    source.reparent(root, Some(outside)).unwrap();
    source.reparent(child, Some(root)).unwrap();
    let leaf = source.spawn("Leaf");
    source.reparent(leaf, Some(child)).unwrap();
    let node = source.entity_mut(child).unwrap();
    node.kind = EntityKind::Audio;
    node.asset = Some("assets/audio/click.wav".into());
    node.script = Some("assets/scripts/child.py".into());
    node.rotation = [1., 2., 3.];
    node.velocity = [3., 2., 1.];
    node.gravity = true;
    node.properties.insert("remove".into(), json!(true));
    node.properties.insert("keep".into(), json!([1, 2]));

    let prefab = Prefab::from_subtree(&source, root).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("root.vprefab");
    prefab.save_new(&path).unwrap();
    let original = std::fs::read(&path).unwrap();
    assert!(prefab.save_new(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    let prefab = Prefab::load(&path).unwrap();
    assert_eq!(prefab.root_id(), root);
    assert_eq!(prefab.entities().len(), 3);
    assert_eq!(
        prefab
            .entities()
            .iter()
            .find(|e| e.id == root)
            .unwrap()
            .parent,
        None
    );

    let mut target = Scene::new(Mode::D3);
    let parent = target.spawn("Target parent");
    let first = prefab
        .instantiate(
            &mut target,
            Some(parent),
            &BTreeMap::from([
                (
                    root,
                    PrefabOverride {
                        position: Some([4., 0., 0.]),
                        ..Default::default()
                    },
                ),
                (
                    child,
                    PrefabOverride {
                        asset: Some(None),
                        properties: BTreeMap::from([
                            ("remove".into(), None),
                            ("custom".into(), Some(json!(null))),
                        ]),
                        ..Default::default()
                    },
                ),
            ]),
        )
        .unwrap();
    let second = prefab
        .instantiate(&mut target, None, &BTreeMap::new())
        .unwrap();
    assert_eq!(first.root, first.ids[&root]);
    assert_eq!(target.entity(first.root).unwrap().parent, Some(parent));
    assert_eq!(target.entity(first.root).unwrap().position, [4., 0., 0.]);
    assert_eq!(target.entity(second.root).unwrap().parent, None);
    assert_eq!(target.entity(second.root).unwrap().position, [0.; 3]);
    for (instance, other) in [(&first, &second), (&second, &first)] {
        for id in instance.ids.values() {
            assert!(source.entity(*id).is_none());
            assert!(!other.ids.values().any(|other_id| other_id == id));
        }
        assert_eq!(
            target.entity(instance.ids[&child]).unwrap().parent,
            Some(instance.root)
        );
        assert_eq!(
            target.entity(instance.ids[&leaf]).unwrap().parent,
            Some(instance.ids[&child])
        );
    }
    let overridden = target.entity(first.ids[&child]).unwrap();
    let default = target.entity(second.ids[&child]).unwrap();
    assert_eq!(overridden.asset, None);
    assert!(!overridden.properties.contains_key("remove"));
    assert_eq!(overridden.properties.get("custom"), Some(&json!(null)));
    assert_eq!(overridden.properties["keep"], json!([1, 2]));
    assert_eq!(overridden.script, default.script);
    assert_eq!(overridden.rotation, [1., 2., 3.]);
    assert_eq!(overridden.velocity, [3., 2., 1.]);
    assert!(overridden.gravity);
    assert_eq!(default.asset.as_deref(), Some("assets/audio/click.wav"));
    assert_eq!(default.properties["remove"], json!(true));
    assert_eq!(
        Scene::from_snapshot(&target.snapshot().unwrap()).unwrap(),
        target
    );
}

#[test]
fn rejected_prefabs_do_not_modify_scene_or_consume_ids() {
    let mut scene = Scene::new(Mode::D2);
    let root = scene.spawn("Root");
    let child = scene.spawn("Child");
    scene.reparent(child, Some(root)).unwrap();
    let prefab = Prefab::from_subtree(&scene, root).unwrap();
    let before = scene.clone();
    assert!(
        prefab
            .instantiate(&mut scene, Some(100), &BTreeMap::new())
            .is_err()
    );
    assert!(
        prefab
            .instantiate(
                &mut scene,
                None,
                &BTreeMap::from([(100, PrefabOverride::default())])
            )
            .is_err()
    );
    assert!(
        prefab
            .instantiate(
                &mut scene,
                None,
                &BTreeMap::from([(
                    root,
                    PrefabOverride {
                        position: Some([f32::INFINITY, 0., 0.]),
                        ..Default::default()
                    }
                )])
            )
            .is_err()
    );
    assert_eq!(scene, before);
    assert!(
        prefab
            .instantiate(&mut Scene::new(Mode::D3), None, &BTreeMap::new())
            .is_err()
    );
    assert!(Prefab::from_subtree(&scene, 100).is_err());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.vprefab");
    prefab.save(&path).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for (index, key, value) in [
        (1, "parent", json!(999)),
        (1, "parent", json!(child)),
        (1, "id", json!(root)),
        (1, "parent", json!(null)),
    ] {
        let mut broken = data.clone();
        broken["entities"][index][key] = value;
        std::fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
        assert!(Prefab::load(&path).is_err());
    }
    let mut future = data;
    future["version"] = json!(99);
    std::fs::write(&path, serde_json::to_vec(&future).unwrap()).unwrap();
    assert!(Prefab::load(&path).is_err());
}
