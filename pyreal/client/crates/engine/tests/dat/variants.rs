//! A pack whose era variants moved between its main tables and `[variant]` draws the same entry
//! for every model and picture in all three eras: run with `--ignored`, naming the pack before
//! the move in `$PYREAL_TEST_PACK_BEFORE` and after it in `$PYREAL_TEST_PACK_AFTER`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pyreal_art_pack::fingerprint::of_record;
use pyreal_art_pack::images::Image;
use pyreal_art_pack::materials::TextureMaterial;
use pyreal_dat::testing::{
    open_classic_store_or_fail, open_launch_store_or_fail, open_store_or_fail,
};
use pyreal_engine::pack::{ArtPack, MaterialPart, PackModel};
use pyreal_primitives::DataId;

/// What `pack`'s model `m` draws: the model, with the pictures its parts name in place of their
/// places among the pack's pictures, which move with the order of its entries.
fn model_drawn(pack: &ArtPack, m: &PackModel) -> (PackModel, Vec<Option<Image>>) {
    let mut m = m.clone();
    let mut pictures = Vec::new();
    for p in m.lods.iter_mut().flat_map(|l| &mut l.primitives) {
        let t = &mut p.material;
        for i in [
            &mut t.base_color_image,
            &mut t.normal_image,
            &mut t.metal_rough_image,
            &mut t.occlusion_image,
            &mut t.height_image,
        ] {
            pictures.push(i.take().and_then(|i| pack.images.get(i as usize)));
        }
    }
    (m, pictures)
}

/// What `pack`'s material `i` draws: the material, with its grit named in place of its place,
/// and its pictures as they are read.
fn material_drawn(
    pack: &ArtPack,
    i: usize,
) -> (TextureMaterial, Option<&String>, Vec<Option<Image>>) {
    let mut m = pack.materials[i].clone();
    let grit = m.grit.take().and_then(|g| pack.grit_names.get(g));
    let parts = [
        MaterialPart::Albedo,
        MaterialPart::Normal,
        MaterialPart::Surface,
    ];
    (
        m,
        grit,
        parts
            .into_iter()
            .map(|p| pack.material_picture(i, p))
            .collect(),
    )
}

fn pack(var: &str) -> ArtPack {
    let path = std::env::var_os(var).unwrap_or_else(|| panic!("{var} names no packed pack"));
    ArtPack::open_packed(Path::new(&path))
        .unwrap_or_else(|e| panic!("{var} at {}: {e}", Path::new(&path).display()))
}

#[test]
#[ignore = "compares the packs $PYREAL_TEST_PACK_BEFORE and $PYREAL_TEST_PACK_AFTER over all three eras"]
fn a_pack_with_its_variants_moved_draws_the_same_entries_in_every_era() {
    let (before, after) = (
        pack("PYREAL_TEST_PACK_BEFORE"),
        pack("PYREAL_TEST_PACK_AFTER"),
    );
    assert_eq!(before.problems, after.problems);
    assert_eq!(before.models.len(), after.models.len());
    assert_eq!(before.materials.len(), after.materials.len());
    let ids: BTreeSet<DataId> = before
        .models
        .iter()
        .chain(&after.models)
        .map(|m| m.id)
        .collect();
    // Each picture with the palettes its materials name, which choose among them.
    let mut pictures: BTreeMap<DataId, BTreeSet<DataId>> = BTreeMap::new();
    for m in before.materials.iter().chain(&after.materials) {
        for &t in &m.textures {
            pictures
                .entry(t)
                .or_default()
                .extend(m.palettes.iter().chain(&m.laid_palettes));
        }
    }
    let shared = |pack: &ArtPack, t: DataId| {
        pack.materials
            .iter()
            .filter(|m| m.textures.contains(&t))
            .count()
            > 1
    };
    let mut wrong = Vec::new();
    for (era, store) in [
        ("End of Retail", open_store_or_fail()),
        ("2005", open_classic_store_or_fail()),
        ("1999", open_launch_store_or_fail()),
    ] {
        let (mut models, mut materials, mut looks) = (0, 0, 0);
        for &id in &ids {
            let a = before.model_for(id, || of_record(&store, id));
            let b = after.model_for(id, || of_record(&store, id));
            let drawn_a = a.map(|i| model_drawn(&before, &before.models[i]));
            if drawn_a != b.map(|i| model_drawn(&after, &after.models[i])) {
                wrong.push(format!("{era}: model {id}"));
            }
            models += usize::from(a.is_some());
            if after.models.iter().filter(|m| m.id == id).count() > 1 {
                let print = |p: &ArtPack, i: Option<usize>| i.map(|i| p.models[i].fingerprint);
                println!(
                    "{era}: {id} is {:?}, drawn as {:?} before and {:?} after",
                    of_record(&store, id),
                    print(&before, a),
                    print(&after, b)
                );
            }
        }
        for (&t, named) in &pictures {
            let all: Vec<DataId> = named.iter().copied().collect();
            let mut asked = vec![(Vec::new(), false), (all.clone(), false), (all, true)];
            asked.extend(
                named
                    .iter()
                    .flat_map(|&p| [(vec![p], false), (vec![p], true)]),
            );
            let print = std::cell::OnceCell::new();
            let record = || *print.get_or_init(|| of_record(&store, t));
            looks += asked.len();
            for (k, (palettes, laid)) in asked.into_iter().enumerate() {
                let a = before.material_for(t, &palettes, laid, record);
                let b = after.material_for(t, &palettes, laid, record);
                let same = match (a, b) {
                    (Some(i), Some(j)) => {
                        let (x, y) = (&before.materials[i], &after.materials[j]);
                        if shared(&before, t) || shared(&after, t) {
                            material_drawn(&before, i) == material_drawn(&after, j)
                        } else {
                            (x.grit.map(|g| &before.grit_names[g]), x.textures.len())
                                == (y.grit.map(|g| &after.grit_names[g]), y.textures.len())
                                && TextureMaterial {
                                    grit: None,
                                    ..x.clone()
                                } == TextureMaterial {
                                    grit: None,
                                    ..y.clone()
                                }
                        }
                    }
                    (None, None) => true,
                    _ => false,
                };
                if !same {
                    wrong.push(format!("{era}: picture {t} in {palettes:?}, laid {laid}"));
                }
                materials += usize::from(a.is_some() && k == 0);
            }
        }
        println!("{era}: {models} of {} models drawn, {materials} of {} pictures drawn, {looks} looks asked", ids.len(), pictures.len());
    }
    assert!(
        wrong.is_empty(),
        "{} differ: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
}
