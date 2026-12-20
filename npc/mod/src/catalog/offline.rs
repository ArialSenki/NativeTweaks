//! The catalogue built outside the game, for tests: from tools/msbdump's
//! dumps of the game's NpcParam (every field), SpEffectParam and English
//! NpcName texts. Where they are: NPCSPAWNER_DUMPS (a folder with
//! npcparam_all.tsv, speffect_all.tsv and npcnames.tsv), else
//! %LOCALAPPDATA%\NPCTestArena-build\msbtool-work. Tests that need it skip
//! when the files are not there (a clean clone).
//!
//! Not known outside the game: which NpcThinkParam rows exist and their
//! battle goals. A row gets the AI the maps give it, else its own id, and a
//! battle goal of 1 (so no row is "no combat").

use std::collections::{BTreeMap, HashMap, HashSet};

use super::*;

pub fn dumps_dir() -> Option<std::path::PathBuf> {
    let dir = match std::env::var_os("NPCSPAWNER_DUMPS") {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("NPCTestArena-build").join("msbtool-work"),
    };
    ["npcparam_all.tsv", "speffect_all.tsv", "npcnames.tsv"].iter().all(|f| dir.join(f).is_file()).then_some(dir)
}

/// A TSV with a header: (column index by name, rows).
fn table(path: &std::path::Path) -> (HashMap<String, usize>, Vec<Vec<String>>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines();
    let head: HashMap<String, usize> =
        lines.next().unwrap_or("").split('\t').enumerate().map(|(i, h)| (h.to_string(), i)).collect();
    (head, lines.map(|l| l.split('\t').map(str::to_string).collect()).collect())
}

/// Every row as build() makes it (see the module's note on AI).
pub fn entries(dir: &std::path::Path) -> Vec<Entry> {
    let (nh, nrows) = table(&dir.join("npcnames.tsv"));
    let mut names: HashMap<i32, String> = HashMap::new();
    let mut all_names: Vec<(i32, String)> = Vec::new();
    for r in &nrows {
        let (Some(id), Some(t)) = (r.get(nh["id"]).and_then(|v| v.parse().ok()), r.get(nh["text"])) else { continue };
        if !names.contains_key(&id) {
            names.insert(id, t.clone());
            all_names.push((id, t.clone()));
        }
    }
    let (sh, srows) = table(&dir.join("speffect_all.tsv"));
    let speffects: HashMap<i32, (f32, f32)> = srows
        .iter()
        .filter_map(|r| {
            let f = |c: &str| r.get(sh[c]).and_then(|v| v.parse::<f32>().ok());
            Some((r.get(sh["id"])?.parse().ok()?, (f("maxHpRate")?, f("physicsAttackPowerRate")?)))
        })
        .collect();
    let mut by_model: BTreeMap<u32, Vec<String>> = Default::default();
    let mut boss_names: BTreeMap<u32, Vec<(i32, String)>> = Default::default();
    for (id, t) in &all_names {
        if (900_000_000..1_000_000_000).contains(id) {
            let chr = ((*id / 1000) % 10_000) as u32;
            let n = by_model.entry(chr).or_default();
            if !n.contains(t) && n.len() < 3 {
                n.push(t.clone());
            }
            boss_names.entry(chr).or_default().push((*id, t.clone()));
        }
    }
    for v in boss_names.values_mut() {
        v.sort_by_key(|x| x.0);
    }
    let community = community_names();
    let (ph, prows) = table(&dir.join("npcparam_all.tsv"));
    let mut out = Vec::new();
    for r in &prows {
        let int = |c: &str| -> i64 { r.get(ph[c]).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as i64 };
        let truthy = |c: &str| -> bool { r.get(ph[c]).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) };
        let id = int("id") as u32;
        let name_id = int("nameId") as i32;
        let own = if name_id > 0 { names.get(&name_id).cloned().unwrap_or_default() } else { String::new() };
        let own = if own == "DLC dummy" { String::new() } else { own.replace(['\t', '\n', '\r'], " ") };
        let placed = placement(id);
        let chr = placed.map(|p| p.3).filter(|m| *m >= 0).map_or((id / 10000) % 10000, |m| m as u32);
        let english =
            community.binary_search_by_key(&id, |(i, _)| *i).ok().map(|i| community[i].1.to_string()).unwrap_or_default();
        let (name, name_source) = if !own.is_empty() {
            (own, "game")
        } else if !english.is_empty() {
            (english.clone(), "smithbox")
        } else if let Some(n) = by_model.get(&chr) {
            (n.join(" / "), "model")
        } else {
            (String::new(), "")
        };
        let role_name = int("roleNameId") as i32;
        let team = int("teamType") as u8;
        let mask = (0..32).fold(0u32, |m, i| if truthy(&format!("modelDispMask{i}")) { m | (1 << i) } else { m });
        let sp3 = int("spEffectID3") as i32;
        let area = speffects
            .get(&sp3)
            .filter(|(hp, _)| *hp > 0.0 && (hp - 1.0).abs() > 0.001)
            .map(|(hp, atk)| (sp3, *hp, *atk));
        out.push(Entry {
            id,
            chr,
            chara_init: placed.map_or(-1, |p| p.4),
            boss: truthy("isSoulGetByBoss") || team == 7,
            boss_name_id: if name_id > 0 { name_id } else { -1 },
            mask,
            name,
            name_source,
            english,
            think: Some(placed.map(|p| p.2).filter(|t| *t > 1).unwrap_or(id)),
            zones: placed.map_or(&[][..], |p| &p.1[..]),
            fighter: false,
            battle_goal: Some(1),
            useful: false,
            title: if role_name > 0 { names.get(&role_name).cloned().unwrap_or_default() } else { String::new() },
            kind: kind_of(team, int("phantomShaderId") > 0),
            team,
            npc_type: int("npcType") as u8,
            hp: int("hp").max(0) as u32,
            runes: int("getSoul").max(0) as u32,
            threat: int("threatLv").max(0) as u32,
            area,
        });
    }
    out.sort_by_key(|e| e.id);
    inherit_from_siblings(&mut out);
    mark_bosses(&mut out, &boss_names);
    fix_forms(&mut out);
    mark_useful(&mut out);
    out
}

/// The rows of the community names alone, as build() names a row without a
/// name of its own (Smithbox's), placed as the maps place it: what a test
/// can check in a clean clone, without the game's dumps.
pub fn community_entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = community_names()
        .into_iter()
        .map(|(id, n)| {
            let placed = placement(id);
            let f = fold(n);
            Entry {
                id,
                chr: placed.map(|p| p.3).filter(|m| *m >= 0).map_or((id / 10000) % 10000, |m| m as u32),
                chara_init: placed.map_or(-1, |p| p.4),
                boss: f.contains("(boss)") || f.contains("[boss]"),
                boss_name_id: -1,
                mask: 0,
                name: n.to_string(),
                name_source: "smithbox",
                english: n.to_string(),
                think: Some(placed.map(|p| p.2).filter(|t| *t > 1).unwrap_or(id)),
                zones: placed.map_or(&[][..], |p| &p.1[..]),
                fighter: false,
                battle_goal: Some(1),
                useful: false,
                title: String::new(),
                kind: "enemy",
                team: 6,
                npc_type: 0,
                hp: 100,
                runes: 0,
                threat: 0,
                area: None,
            }
        })
        .collect();
    inherit_from_siblings(&mut out);
    mark_bosses(&mut out, &Default::default());
    mark_useful(&mut out);
    out
}

/// A row's label as 1.2.0-beta2 made it (to compare with).
fn label_before(p: &Picked) -> String {
    let (e, tag) = (p.e, p.tag);
    let mut label = if e.english.is_empty() || fold(&e.name).contains(&fold(&e.english)) {
        format!("[{tag}] {} ({})", e.name, e.id)
    } else {
        format!("[{tag}] {} / {} ({})", e.name, e.english, e.id)
    };
    let info = place_and_health(e);
    if !info.is_empty() {
        label.push_str(" - ");
        label.push_str(&info);
    }
    label
}

/// Both views (one per character and type; every row), sorted as list()
/// sorts them: (view, labels before, labels now).
pub fn labels(rows: &[Entry]) -> Vec<(&'static str, Vec<String>, Vec<Hit>)> {
    [("characters", false), ("every row", true)]
        .into_iter()
        .map(|(view, all)| {
            let f = Filter { all, ..Default::default() };
            let mut picked = f.pick(rows);
            picked.sort_by_cached_key(|p| (p.rank, fold(if p.e.name.is_empty() { &p.e.english } else { &p.e.name }), p.e.chr, p.order, p.e.id));
            (view, picked.iter().map(label_before).collect(), hits_of(&picked))
        })
        .collect()
}

/// The longest label a list may show, in UTF-16 units (the talk menu shows
/// 150: talk::ROW_MAX).
pub const LABEL_MAX: usize = 130;

/// What every list of `rows` must keep: no label longer than LABEL_MAX
/// unless it was already, none longer than before, and no two rows that read
/// differently before (but for their id; spaces aside) reading the same now.
/// Returns (rows, shorter ones, longest before, longest now, rows wider than
/// ROW_FIT with five-digit health, per view).
pub fn check(rows: &[Entry]) -> (usize, usize, usize, usize, Vec<(&'static str, usize)>) {
    let (mut shorter, mut total, mut max_before, mut max_now) = (0, 0, 0, 0);
    let mut wide = Vec::new();
    let norm = |s: &str, id: u32| s.replacen(&format!(" ({id})"), "", 1).split_whitespace().collect::<Vec<_>>().join(" ");
    for (view, before, now) in labels(rows) {
        let mut seen: HashMap<String, (String, u32)> = HashMap::new();
        let mut over = 0;
        for (b, h) in before.iter().zip(&now) {
            let (lb, ln) = (b.encode_utf16().count(), h.label.encode_utf16().count());
            assert!(ln <= lb, "{view}: longer than before:\n  {b}\n  {}", h.label);
            assert!(ln <= LABEL_MAX.max(lb), "{view}: {ln} units: {}", h.label);
            assert!(h.label.contains(&format!(" ({}) ", h.id)) || h.label.ends_with(&format!(" ({})", h.id)), "{view}: no id: {}", h.label);
            total += 1;
            shorter += (ln < lb) as usize;
            let digits = h.label.split(" - ").find_map(|p| p.strip_suffix(" HP")).map_or(5, |d| d.chars().count());
            over += (h.label.chars().count() + 5usize.saturating_sub(digits) > ROW_FIT) as usize;
            max_before = max_before.max(lb);
            max_now = max_now.max(ln);
            let (kb, kn) = (norm(b, h.id), norm(&h.label, h.id));
            if let Some((other, id)) = seen.insert(kn.clone(), (kb.clone(), h.id)) {
                assert_eq!(other, kb, "{view}: rows {id} and {} now read the same: {kn}", h.id);
            }
        }
        wide.push((view, over));
    }
    (total, shorter, max_before, max_now, wide)
}

/// The whole catalogue as the game names it, when the dumps are there.
#[test]
fn game_catalog_labels_are_short_and_distinct() {
    let Some(dir) = dumps_dir() else {
        eprintln!("no dumps of the game: skipped");
        return;
    };
    let (total, shorter, before, now, wide) = check(&entries(&dir));
    eprintln!("game catalogue: {total} list rows, {shorter} shorter, longest {before} -> {now}; wider than {ROW_FIT}: {wide:?}");
    assert!(total > 10_000 && shorter > 500, "{total} {shorter}");
}

/// The community names (always here).
#[test]
fn community_catalog_labels_are_short_and_distinct() {
    let (total, shorter, before, now, wide) = check(&community_entries());
    eprintln!("community catalogue: {total} list rows, {shorter} shorter, longest {before} -> {now}; wider than {ROW_FIT}: {wide:?}");
    assert!(total > 5_000 && shorter > 100, "{total} {shorter}");
}

/// Writes every label (both views) to NPCSPAWNER_LABELS_OUT (a .tsv: view,
/// UTF-16 length, id, label) and prints the longest.
/// `python -I build.py test --lib dump_labels -- --ignored --nocapture`
#[test]
#[ignore]
fn dump_labels() {
    let Some(dir) = dumps_dir() else {
        eprintln!("no dumps: skipped");
        return;
    };
    let rows = entries(&dir);
    let views = labels(&rows);
    let mut out = String::from("view\tlen\tid\tlabel\n");
    for (view, _, hits) in &views {
        for h in hits.iter() {
            out.push_str(&format!("{view}\t{}\t{}\t{}\n", h.label.encode_utf16().count(), h.id, h.label));
        }
    }
    if let Some(p) = std::env::var_os("NPCSPAWNER_LABELS_OUT") {
        std::fs::write(&p, out).unwrap();
    }
    let mut seen = HashSet::new();
    let mut longest: Vec<&Hit> = views.iter().flat_map(|v| v.2.iter()).filter(|h| seen.insert(h.label.clone())).collect();
    longest.sort_by_key(|h| std::cmp::Reverse(h.label.encode_utf16().count()));
    for h in longest.iter().take(15) {
        eprintln!("{:4} {}", h.label.encode_utf16().count(), h.label);
    }
}
