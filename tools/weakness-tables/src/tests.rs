//! The generator against the Drudge Skulker's rows in each form a world database comes in, with
//! its shares worked by hand, and against the whole databases where they are on disk.

use pyreal_automation::weakness::{Table, TYPES};

use crate::sql::{Reader, Statement, Value};
use crate::{armor_mod, World};

/// The tables' columns as ACE's dump creates them.
const CREATES: &str = "
CREATE TABLE `weenie` (
  `class_Id` int(10) unsigned NOT NULL COMMENT 'Unique Id of this Weenie',
  `class_Name` varchar(100) NOT NULL,
  `type` int(5) NOT NULL DEFAULT '0' COMMENT 'WeenieType for this Weenie',
  `last_Modified` datetime NOT NULL DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`class_Id`),
  UNIQUE KEY `class_Name_UNIQUE` (`class_Name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8;
CREATE TABLE `weenie_properties_float` (
  `id` int(10) unsigned NOT NULL AUTO_INCREMENT,
  `object_Id` int(10) unsigned NOT NULL,
  `type` smallint(5) unsigned NOT NULL DEFAULT '0',
  `value` double NOT NULL DEFAULT '0',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB;
CREATE TABLE `weenie_properties_int` (
  `id` int(10) unsigned NOT NULL AUTO_INCREMENT,
  `object_Id` int(10) unsigned NOT NULL,
  `type` smallint(5) unsigned NOT NULL DEFAULT '0',
  `value` int(10) NOT NULL DEFAULT '0',
  PRIMARY KEY (`id`)
) ENGINE=InnoDB;
CREATE TABLE `weenie_properties_string` (
  `id` int(10) unsigned NOT NULL AUTO_INCREMENT,
  `object_Id` int(10) unsigned NOT NULL,
  `type` smallint(5) unsigned NOT NULL DEFAULT '0',
  `value` text NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB;
CREATE TABLE `weenie_properties_bool` (
  `id` int(10) unsigned NOT NULL AUTO_INCREMENT,
  `object_Id` int(10) unsigned NOT NULL,
  `type` smallint(5) unsigned NOT NULL DEFAULT '0',
  `value` bit(1) NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB;
CREATE TABLE `weenie_properties_body_part` (
  `id` int(10) unsigned NOT NULL AUTO_INCREMENT COMMENT 'Unique Id of this Property',
  `object_Id` int(10) unsigned NOT NULL COMMENT 'Id of the object this property belongs to',
  `key` smallint(5) unsigned NOT NULL COMMENT 'Type of Property the value applies to (PropertySkill.????)',
  `d_Type` int(10) NOT NULL,
  `d_Val` int(10) NOT NULL,
  `d_Var` float NOT NULL,
  `base_Armor` int(10) NOT NULL,
  `armor_Vs_Slash` int(10) NOT NULL,
  `armor_Vs_Pierce` int(10) NOT NULL,
  `armor_Vs_Bludgeon` int(10) NOT NULL,
  `armor_Vs_Cold` int(10) NOT NULL,
  `armor_Vs_Fire` int(10) NOT NULL,
  `armor_Vs_Acid` int(10) NOT NULL,
  `armor_Vs_Electric` int(10) NOT NULL,
  `armor_Vs_Nether` int(10) NOT NULL,
  `b_h` int(10) NOT NULL,
  `h_l_f` float NOT NULL,
  `m_l_f` float NOT NULL,
  `l_l_f` float NOT NULL,
  `h_r_f` float NOT NULL,
  `m_r_f` float NOT NULL,
  `l_r_f` float NOT NULL,
  `h_l_b` float NOT NULL,
  `m_l_b` float NOT NULL,
  `l_l_b` float NOT NULL,
  `h_r_b` float NOT NULL,
  `m_r_b` float NOT NULL,
  `l_r_b` float NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `wcid_bodypart_type_uidx` (`object_Id`,`key`)
) ENGINE=InnoDB AUTO_INCREMENT=83289 DEFAULT CHARSET=utf8;
";

/// The skulker's body parts after its id: key, damage, base armour, the armour columns, height
/// and the twelve hit chances, as the End of Retail database has them.
const SKULKER_PARTS: [&str; 9] = [
    "0,4,0,0,3,3,3,3,2,2,3,1,0,1,0.33,0,0,0.33,0,0,0.33,0,0,0.33,0,0",
    "1,4,0,0,7,6,7,8,4,4,7,3,0,2,0.44,0.17,0,0.44,0.17,0,0.44,0.17,0,0.44,0.17,0",
    "2,4,0,0,7,6,7,8,4,4,7,3,0,3,0,0.17,0,0,0.17,0,0,0.17,0,0,0.17,0",
    "3,4,0,0,5,5,5,6,3,3,5,2,0,1,0.23,0.03,0,0.23,0.03,0,0.23,0.03,0,0.23,0.03,0",
    "4,4,0,0,7,6,7,8,4,4,7,3,0,2,0,0.3,0,0,0.3,0,0,0.3,0,0,0.3,0",
    "5,4,2,0.75,5,5,5,6,3,3,5,2,0,2,0,0.2,0,0,0.2,0,0,0.2,0,0,0.2,0",
    "6,4,0,0,5,5,5,6,3,3,5,2,0,3,0,0.13,0.18,0,0.13,0.18,0,0.13,0.18,0,0.13,0.18",
    "7,4,0,0,5,5,5,6,3,3,5,2,0,3,0,0,0.6,0,0,0.6,0,0,0.6,0,0,0.6",
    "8,4,3,0.75,5,5,5,6,3,3,5,2,0,3,0,0,0.22,0,0,0.22,0,0,0.22,0,0,0.22",
];

/// The skulker's armour against each type and resistances (End of Retail).
const SKULKER_FLOATS: [(u32, f64); 16] = [
    (13, 0.9),
    (14, 1.0),
    (15, 1.1),
    (16, 0.6),
    (17, 0.6),
    (18, 1.0),
    (19, 0.36),
    (64, 0.86),
    (65, 0.75),
    (66, 0.66),
    (67, 1.42),
    (68, 1.42),
    (69, 0.75),
    (70, 1.42),
    (3, 0.067),
    (71, 1.0),
];

/// The End of Retail dump's form: no column lists, one statement per table, ids first, a bit
/// column as a raw byte.
fn dump() -> String {
    let mut s = String::from("-- MySQL dump\n/*!40101 SET NAMES utf8 */;\n");
    s.push_str(CREATES);
    s.push_str(
        "INSERT INTO `weenie` VALUES (6,'banderlingscout',10,'2022-08-22 03:09:27'),\
         (7,'drudgeskulker',10,'2022-08-22 03:09:27'),(8,'guardnpc',10,'2005-02-09 10:00:00'),\
         (9,'longsword',6,'2005-02-09 10:00:00');\n",
    );
    let floats: Vec<String> = SKULKER_FLOATS
        .iter()
        .enumerate()
        .map(|(i, (k, v))| format!("({},7,{k},{v})", i + 1))
        .collect();
    s.push_str(&format!(
        "INSERT INTO `weenie_properties_float` VALUES {};\n",
        floats.join(",")
    ));
    s.push_str(
        "INSERT INTO `weenie_properties_int` VALUES (1,7,1,16),(2,7,2,3),(3,8,2,31);\n\
         INSERT INTO `weenie_properties_string` VALUES (1,7,1,'Drudge Skulker'),\
         (2,8,1,'Guard O\\'Brien'),(3,9,1,'Longsword'),(4,6,1,'Banderling Scout');\n",
    );
    s.push_str("INSERT INTO `weenie_properties_bool` VALUES (1,7,19,'\u{1}'),(2,8,19,'\\0');\n");
    let parts: Vec<String> = SKULKER_PARTS
        .iter()
        .enumerate()
        .map(|(i, p)| format!("({},7,{p})", i + 1))
        .collect();
    s.push_str(&format!(
        "INSERT INTO `weenie_properties_body_part` VALUES {};\n",
        parts.join(",")
    ));
    s.push_str("INSERT INTO `weenie_properties_body_part` VALUES (20,8,0,4,0,0,5,5,5,5,5,5,5,5,0,1,1,1,1,1,1,1,1,1,1,1,1,1);\n");
    s
}

/// The Launch world base's form: column lists, a row a line, bits as numbers.
fn projection() -> String {
    let mut s = String::from("-- ACE-schema projection.\nSET NAMES utf8mb4;\n");
    s.push_str(CREATES);
    s.push_str(
        "INSERT INTO `weenie` (`class_Id`,`class_Name`,`type`,`last_Modified`) VALUES\n\
         (7,'drudgeskulker',10,'2005-02-09 10:00:00');\n\
         INSERT INTO `weenie_properties_string` (`id`,`object_Id`,`type`,`value`) VALUES\n\
         (1,7,1,'Drudge Skulker');\n\
         INSERT INTO `weenie_properties_bool` (`id`,`object_Id`,`type`,`value`) VALUES\n(1,7,19,1);\n",
    );
    s.push_str("INSERT INTO `weenie_properties_float` (`id`,`object_Id`,`type`,`value`) VALUES\n");
    let floats: Vec<String> = SKULKER_FLOATS
        .iter()
        .enumerate()
        // At launch its electric armour was 0.6.
        .map(|(i, (k, v))| format!("({},7,{k},{})", i + 1, if *k == 19 { 0.6 } else { *v }))
        .collect();
    s.push_str(&floats.join(",\n"));
    s.push_str(";\nINSERT INTO `weenie_properties_body_part` (`id`,`object_Id`,`key`,`d_Type`,`d_Val`,`d_Var`,`base_Armor`,`armor_Vs_Slash`,`armor_Vs_Pierce`,`armor_Vs_Bludgeon`,`armor_Vs_Cold`,`armor_Vs_Fire`,`armor_Vs_Acid`,`armor_Vs_Electric`,`armor_Vs_Nether`,`b_h`,`h_l_f`,`m_l_f`,`l_l_f`,`h_r_f`,`m_r_f`,`l_r_f`,`h_l_b`,`m_l_b`,`l_l_b`,`h_r_b`,`m_r_b`,`l_r_b`) VALUES\n");
    let parts: Vec<String> = SKULKER_PARTS
        .iter()
        .enumerate()
        .map(|(i, p)| format!("({},7,{p})", i + 1))
        .collect();
    s.push_str(&parts.join(",\n"));
    s.push_str(";\n");
    s
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.0005
}

/// slash, pierce, bludgeon, fire, cold, acid, lightning, nether
const FIRE: usize = 3;
const SLASH: usize = 0;
const LIGHTNING: usize = 6;
const NETHER: usize = 7;

#[test]
fn armour_lets_through_two_hundred_thirds_over_itself_and_more_below_zero() {
    assert!(near(armor_mod(0.0), 1.0));
    assert!(near(armor_mod(1.8), 0.97371));
    assert!(near(armor_mod(4.2), 0.940734));
    assert!(near(armor_mod(200.0 / 3.0), 0.5));
    assert!(near(armor_mod(-200.0 / 3.0), 2.0));
}

#[test]
fn the_skulkers_shares_from_an_ace_dump_are_the_ones_worked_by_hand() {
    let mut w = World::default();
    w.read(dump().as_bytes());
    let names: Vec<_> = w
        .creatures()
        .iter()
        .map(|c| (c.wcid, c.name.clone()))
        .collect();
    // The guard cannot be attacked, the sword is no creature, and the scout has no species or
    // body parts in this cut of the database.
    assert_eq!(names, vec![(7, Some("Drudge Skulker".to_owned()))]);
    let c = w.creatures()[0];
    assert_eq!(c.species, Some(3));
    assert_eq!(c.attackable, Some(true));
    assert_eq!(w.weenies[&8].name.as_deref(), Some("Guard O'Brien"));
    let (hit, spell) = c.shares();
    // Fire: ALs 1.8, 4.2 and 3.0 by part; high 0.95534, middle 0.94657, low 0.95694; their mean
    // 0.95295 times the resistance 1.42.
    assert!(near(hit[FIRE], 1.353_19), "{}", hit[FIRE]);
    // Slash: ALs 2.7, 6.3, 4.5; mean 0.93112 times 0.86.
    assert!(near(hit[SLASH], 0.800_77), "{}", hit[SLASH]);
    // Lightning: ALs 1.08, 2.52, 1.8; mean 0.97120 times 1.42.
    assert!(near(hit[LIGHTNING], 1.379_1), "{}", hit[LIGHTNING]);
    // Nether: no armour mod or resistance given, both 1, and a base of 7 at most.
    assert!(hit[NETHER] < 1.0 && hit[NETHER] > 0.9);
    assert!(near(spell[FIRE], 1.42) && near(spell[NETHER], 1.0));
    let t = w.table("Test", "eor", "2026-12-01", "the test's dump");
    assert_eq!(t.rows.len(), 1);
    let back = Table::read(&t.write()).unwrap();
    assert_eq!(back, t);
    let s = back.exact(Some(7), "Drudge Skulker").unwrap();
    assert!(near(f64::from(s.hit(TYPES[FIRE]).unwrap()), 1.353));
}

#[test]
fn the_launch_world_bases_rows_a_line_with_column_lists_read_the_same() {
    let mut w = World::default();
    w.read(projection().as_bytes());
    let c = w.creatures()[0];
    assert_eq!(c.wcid, 7);
    let (hit, _) = c.shares();
    assert!(near(hit[FIRE], 1.353_19));
    // Electric armour 0.6, as fire's: the same share.
    assert!(near(hit[LIGHTNING], 1.353_19));
}

#[test]
fn a_patch_deletes_and_rewrites_a_creature_with_comments_between_its_rows() {
    let mut w = World::default();
    w.read(dump().as_bytes());
    let patch = "DELETE FROM `weenie` WHERE `class_Id` = 7;\n\
        INSERT INTO `weenie` (`class_Id`, `class_Name`, `type`, `last_Modified`)\n\
        VALUES (7, 'drudgeskulker', 10, '2026-01-01 00:00:00') /* Creature */;\n\
        INSERT INTO `weenie_properties_string` (`object_Id`, `type`, `value`)\n\
        VALUES (7,   1, 'Drudge Skulker; the Fiery') /* Name */;\n\
        INSERT INTO `weenie_properties_float` (`object_Id`, `type`, `value`)\n\
        VALUES (7,  67,       2) /* ResistFire */\n     , (7,  68,     0.5) /* ResistCold */;\n";
    w.read(patch.as_bytes());
    let c = &w.weenies[&7];
    assert_eq!(c.name.as_deref(), Some("Drudge Skulker; the Fiery"));
    assert!(c.parts.is_empty(), "the old body went with the old weenie");
    let (hit, spell) = c.shares();
    assert!(near(hit[FIRE], 2.0), "no parts: no armour");
    assert!(near(spell[4], 0.5));
    // No species and no body parts: not a creature the table holds.
    assert!(w.creatures().is_empty());
}

#[test]
fn the_reader_keeps_quotes_escapes_and_skips_other_tables() {
    let text = b"INSERT INTO `recipe` VALUES (1,'a;b');\nINSERT INTO `weenie_properties_string` VALUES (1,2,1,'it''s \\\\ \\n'), (2,2,3,NULL);\n";
    let got: Vec<Statement> = Reader::new(text, &crate::TABLES, Default::default()).collect();
    assert_eq!(got.len(), 1);
    let Statement::Insert { rows, .. } = &got[0] else {
        panic!("{got:?}")
    };
    assert_eq!(rows[0][3], Value::Text(b"it's \\ \n".to_vec()));
    assert_eq!(rows[1][3], Value::Null);
}

/// The whole databases the local worlds load, where they are on disk:
/// `PYREAL_TEST_WORLD_DB=~/Library/Caches/Empyrean/world-database PYREAL_TEST_LAUNCH_WORLD_BASE=<world.sql>
/// cargo test --release -p pyreal-weakness-tables -- --ignored`
#[test]
#[ignore = "needs the world databases on disk"]
fn each_eras_database_makes_the_table_pyreal_ships() {
    let db = std::env::var("PYREAL_TEST_WORLD_DB").expect("PYREAL_TEST_WORLD_DB");
    let launch =
        std::env::var("PYREAL_TEST_LAUNCH_WORLD_BASE").expect("PYREAL_TEST_LAUNCH_WORLD_BASE");
    let shipped_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../core/automation/src/weakness/tables");
    for (era, file) in [
        ("eor", format!("{db}/ACE-World-Database-v0.9.296.sql")),
        ("infiltration", format!("{db}/ACE-World-16PY-db-v0.8.8.sql")),
        ("launch", launch.clone()),
    ] {
        let mut w = World::default();
        w.read(&std::fs::read(&file).expect("the database"));
        let shipped =
            Table::read(&std::fs::read_to_string(shipped_dir.join(format!("{era}.tsv"))).unwrap())
                .unwrap();
        let made = w.table(&shipped.world, era, &shipped.made, &shipped.source);
        assert_eq!(
            made.write(),
            shipped.write(),
            "{era}: the shipped table is this database's"
        );
        let skulker = w.weenies[&7].shares().0;
        assert!(near(skulker[FIRE], 1.353_19), "{era}");
    }
}

/// A guard with one body part, the chest, struck from every quadrant, no armour or resistance of
/// its own, and a create list: a breastplate it always wears, a weaker one that fits the same
/// place, a rolled helm, and a sword.
fn armoured_guard() -> String {
    let mut s = String::from("SET NAMES utf8mb4;\n");
    s.push_str(
        "INSERT INTO `weenie` (`class_Id`,`class_Name`,`type`) VALUES\n\
         (50,'guard',10),(51,'breastplate',2),(52,'oldbreastplate',2),(53,'helm',2),(54,'sword',6);\n\
         INSERT INTO `weenie_properties_string` (`object_Id`,`type`,`value`) VALUES\n\
         (50,1,'Armoured Guard');\n\
         INSERT INTO `weenie_properties_int` (`object_Id`,`type`,`value`) VALUES\n\
         (50,2,31),\n\
         (51,4,1024),(51,9,512),(51,28,100),\n\
         (52,4,1024),(52,9,512),(52,28,40),\n\
         (53,4,16384),(53,9,1),(53,28,500);\n\
         INSERT INTO `weenie_properties_float` (`object_Id`,`type`,`value`) VALUES\n\
         (51,13,1.0),(51,17,0.5),(51,16,3.0),(51,14,-0.5),(52,13,2.0);\n\
         INSERT INTO `weenie_properties_create_list` (`object_Id`,`destination_Type`,`weenie_Class_Id`,`shade`) VALUES\n\
         (50,10,53,0.5),(50,8,0,0.5),(50,2,52,0),(50,2,51,0),(50,2,54,0);\n",
    );
    s.push_str("INSERT INTO `weenie_properties_body_part` (`object_Id`,`key`,`base_Armor`,`h_l_f`,`m_l_f`,`l_l_f`,`h_r_f`,`m_r_f`,`l_r_f`,`h_l_b`,`m_l_b`,`l_l_b`,`h_r_b`,`m_r_b`,`l_r_b`) VALUES\n(50,1,0,1,1,1,1,1,1,1,1,1,1,1,1);\n");
    s
}

#[test]
fn always_worn_armour_adds_its_level_times_its_own_mod_to_the_parts_it_covers() {
    let mut w = World::default();
    w.read(armoured_guard().as_bytes());
    let c = &w.weenies[&50];
    assert_eq!(
        c.wield_list,
        vec![52, 51, 54],
        "the rolled helm and the empty roll are left out"
    );
    let worn: Vec<u32> = w.worn(c).iter().map(|p| p.wcid).collect();
    assert_eq!(
        worn,
        vec![51],
        "the higher level wins the chest; the sword is no armour"
    );
    let (hit, spell) = c.shares_wearing(&w.worn(c), w.server);
    // Slash: 100 x 1.0, 66.67 / 166.67.
    assert!(near(hit[SLASH], 0.4), "{}", hit[SLASH]);
    // Pierce: 100 x -0.5, 1 + 50 / 66.67.
    assert!(near(hit[1], 1.75), "{}", hit[1]);
    // Fire: 100 x 0.5, 66.67 / 116.67.
    assert!(near(hit[FIRE], 0.571_43), "{}", hit[FIRE]);
    // Cold: 3.0 clamped to 2, 66.67 / 266.67.
    assert!(near(hit[4], 0.25), "{}", hit[4]);
    // Bludgeon: no mod on the piece, 0.
    assert!(near(hit[2], 1.0), "{}", hit[2]);
    // Nether: none on the piece counts 1 on Empyrean (V273).
    assert!(near(hit[NETHER], 0.4), "{}", hit[NETHER]);
    assert!(near(spell[FIRE], 1.0), "spells pass armour");
    let row = w.rows().into_iter().find(|r| r.wcid == Some(50)).unwrap();
    assert!(near(f64::from(row.shares.hit(TYPES[SLASH]).unwrap()), 0.4));
    // Wearing nothing, as before.
    assert!(near(c.shares().0[SLASH], 1.0));
}

#[test]
fn on_ace_a_worn_piece_with_no_nether_mod_adds_nothing_against_nether() {
    let mut w = World {
        server: crate::Server::Ace,
        ..World::default()
    };
    w.read(armoured_guard().as_bytes());
    let row = w.rows().into_iter().find(|r| r.wcid == Some(50)).unwrap();
    assert!(near(f64::from(row.shares.hit(TYPES[NETHER]).unwrap()), 1.0));
    assert!(near(f64::from(row.shares.hit(TYPES[SLASH]).unwrap()), 0.4));
}

#[test]
fn a_piece_on_another_part_frees_the_chest_and_a_patch_dropping_the_list_wears_nothing() {
    let mut w = World::default();
    // The breastplate now covers the head only, so the old one takes the chest: 40 x 2.0.
    let s = armoured_guard().replace("(51,4,1024)", "(51,4,16384)");
    w.read(s.as_bytes());
    let c = &w.weenies[&50];
    let worn: Vec<u32> = w.worn(c).iter().map(|p| p.wcid).collect();
    assert_eq!(worn, vec![51, 52]);
    let slash = c.shares_wearing(&w.worn(c), w.server).0[SLASH];
    assert!(near(slash, 0.454_55), "{slash}");
    let mut w = World::default();
    w.read(armoured_guard().as_bytes());
    w.read(b"DELETE FROM `weenie_properties_create_list` WHERE `object_Id` = 50;\n");
    let c = &w.weenies[&50];
    assert!(w.worn(c).is_empty());
}
