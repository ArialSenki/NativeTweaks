//! The spawned characters and what can be done with them.

use std::time::{Duration, Instant};

use eldenring::{
    cs::{CSDebugChrCreator, ChrIns, ChrInsExt, EnemyIns, FieldInsHandle, WorldChrMan},
    position::HavokPosition,
    rotation::Quaternion,
};
use fromsoftware_shared::Superclass;

use crate::{
    config::{AiMode, Config, Fight, Placement, Team},
    formation::{self, Lcg},
    game::{self, SpawnArgs},
    log,
};

/// Spirit-ash team (NpcParam teamType 47): fights for the player. Confirmed
/// in game (NativeTweaks' Melina companion, phase 0 of this mod).
pub const TEAM_PLAYER_SIDE: u8 = 47;
const COPY_RANGE: f32 = 30.0;
const SPAWN_TIMEOUT: Duration = Duration::from_secs(10);
/// Destroying a character unloads its model and resources; 76 in one frame
/// froze the game in 0.1.1 (3 per frame still stuttered), so one per frame.
const DESTROY_PER_FRAME: usize = 1;
/// An ally left beyond FollowDistance this long comes back to the player.
const FOLLOW_AFTER: Duration = Duration::from_secs(4);
/// ChrIns offset of the home point (Havok x, y, z), WW 2.7.2.0.
const HOME_OFFSET: usize = 0x80;
/// The debug creator's manipulator type of the AI (ComManipulator). 1.0.0-beta
/// research, the PlayerIns factory's switch: 7 is FollowManipulator, which
/// mirrors the player's moves (not a follower).
const MANIP_AI: i32 = 5;
/// ChrIns byte and bit the game's companions (spirit ashes) have: the AI's
/// GetBuddyFollowType (WW 2.7.2.0 0x1402FDE50) checks it first.
const BUDDY_FLAG_OFFSET: usize = 0x1C9;
const BUDDY_FLAG_BIT: u8 = 0x4;
/// A human spirit ash (Nepheli Loux Puppet, NpcParam and NpcThinkParam
/// 100000020): what human allies without an ally row of their own (an
/// invader or NPC put on the ally side) spawn as with BuddyAi, with their
/// own looks. The companion logic is in the AI of spirit ashes and co-op
/// summons; an invader's or NPC's AI never asks for it.
const BUDDY_HUMAN_THINK: i32 = 100000020;
/// AI of a human invader (Millicent's, NpcThinkParam 543480000): what a human
/// with no fighting version spawned as an enemy gets. It fights with the
/// character's own equipment.
const INVADER_HUMAN_THINK: i32 = 543480000;
/// How often the home point of following allies is set behind the player.
const FOLLOW_NUDGE: Duration = Duration::from_millis(500);
/// Following allies closer than this are left alone.
const FOLLOW_NEAR: f32 = 6.0;
/// A dead character's body is frozen this long after it dies (after its
/// death animation).
const BODY_TIME: Duration = Duration::from_secs(6);


/// What the debug creator is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Template {
    pub chr_id: i32,
    pub npc_param_id: i32,
    pub think_id: i32,
    pub chara_init_id: i32,
}

#[derive(Clone, Copy)]
struct Request {
    template: Template,
    cfg: Config,
    pos: [f32; 3],
    yaw: f32,
    /// The Spawned::id it keeps when it is the same character spawned again
    /// (side, parts, equipment changed): the talk menu's pages of it stay
    /// valid. 0 = a new one.
    keep_id: u32,
}

pub struct Spawned {
    /// Stays the same while it lives (the talk menu's list refers to it).
    pub id: u32,
    pub handle: FieldInsHandle,
    pub template: Template,
    pub cfg: Config,
    pub spawn_pos: [f32; 3],
    pub spawn_yaw: f32,
    pub origin_team: u8,
    pub dead: bool,
    /// Since when an ally has been beyond FollowDistance.
    far_since: Option<Instant>,
    /// Health last frame (DamageTaken scales what it lost since).
    last_hp: i32,
    /// The model's own scale (Size multiplies it).
    orig_scale: [f32; 3],
    /// When the Scaling SpEffect was last checked.
    scaling_checked: Option<Instant>,
    /// When it died (a dead boss is frozen a few seconds later, so the game
    /// does not play its defeat fade again when it is drawn anew).
    dead_since: Option<Instant>,
    /// Its model parts while alive (its death can hide most of them: Malenia
    /// keeps one piece, meant to fade away).
    alive_mask: Option<u32>,
    /// When its model parts were last looked for, and how many times: read
    /// only until found (at most every MASK_EVERY, MASK_TRIES times). Reading
    /// them every frame for every character (each read asks Windows whether
    /// the memory is readable) made the game slow with a few humans.
    mask_read: Option<Instant>,
    mask_tries: u8,
    /// What its map's events would do for it (bossfix).
    fix: crate::bossfix::BossFix,
    /// A leap out of sight its map's event finishes (Radahn's meteor).
    leap: crate::bossfix::LeapState,
    /// Where it was when the leap started.
    leap_from: [f32; 3],
    /// When its map's SpEffects (bossfix::Marker) were last checked.
    marker_checked: Option<Instant>,
}

const MASK_EVERY: Duration = Duration::from_millis(500);
const MASK_TRIES: u8 = 40;

/// Player data copied out of WorldChrMan for this frame.
#[derive(Clone, Copy)]
pub struct PlayerView {
    pub ptr: usize,
    pub pos: [f32; 3],
    pub forward: [f32; 2],
    pub target: Option<[f32; 3]>,
    pub team: u8,
}

#[derive(Default)]
pub struct Arena {
    /// CSDebugChrCreator (0 = not looked up yet or not found).
    pub creator: usize,
    pub creator_checked: bool,
    pending: Vec<Request>,
    waiting: Option<(Instant, usize, Request)>,
    pub spawned: Vec<Spawned>,
    /// Removed characters: hidden at once, destroyed (slot freed) a second later.
    doomed: Vec<(FieldInsHandle, Instant)>,
    /// Hidden characters that could not be destroyed; they keep their slot
    /// until the next loading screen empties the debug ChrSet.
    pub kept_hidden: u32,
    /// The game's allocator lookup (game::find_allocator_lookup), 0 = destroy off.
    pub lookup: usize,
    /// Destroyed / kept since the last report (reported when `doomed` empties).
    run_destroyed: u32,
    run_kept: u32,
    pub saved_point: Option<[f32; 3]>,
    last: Option<(Template, Config)>,
    /// Most recent templates first (for the dialog's list), at most 8.
    pub recent: Vec<Template>,
    rng: Option<Lcg>,
    /// Research: the first spawns of a session look for the point their AI
    /// goes back to (handle, spawned at, stage, spawn point, matches).
    probes: Vec<(FieldInsHandle, Instant, u8, [f32; 3], Vec<(String, usize, &'static str)>)>,
    probes_done: u32,
    /// Id of the next spawned character (Spawned::id).
    next_id: u32,
    /// Last time following allies got their home point behind the player.
    follow_nudged: Option<Instant>,
    /// Last follow log line (one every few seconds).
    follow_logged: Option<Instant>,
    /// NpcThinkParam rows given isBuddyAI = 1, with their own value.
    buddy_rows: Vec<(u32, u8)>,
    /// NpcParam rows given the spirit-ash team (47) for a spawn, with their
    /// own team; given back once that spawn is done.
    team_rows: Vec<(u32, u8)>,
    /// NpcParam rows given other model parts for a spawn, with their own.
    mask_rows: Vec<(u32, u32)>,
    /// CharaInitParam rows with pieces left out for a spawn: (row, its own
    /// values of EQUIP_SLOTS).
    equip_rows: Vec<(u32, [i32; EQUIP_FIELDS])>,
    /// Boss health bar slots in use: (slot, our character, what was there).
    boss_bars: Vec<(usize, FieldInsHandle, i32, FieldInsHandle)>,

    last_summary: Option<Instant>,
}

fn pos_of(chr: &ChrIns) -> [f32; 3] {
    let p = chr.modules.physics.position;
    [p.0, p.1, p.2]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn set_yaw(chr: &mut ChrIns, yaw: f32) {
    let [x, y, z, w] = formation::yaw_quat(yaw);
    let physics = &mut chr.modules.physics;
    physics.orientation = Quaternion(x, y, z, w);
    physics.interpolated_orientation = Quaternion(x, y, z, w);
}

fn teleport(chr: &mut ChrIns, pos: [f32; 3]) {
    let physics = &mut chr.modules.physics;
    let w = physics.position.3;
    physics.position = HavokPosition(pos[0], pos[1], pos[2], w);
    physics.chr_proxy_pos_update_requested = true;
}

impl Arena {
    fn creator<'a>(&self) -> Option<&'a mut CSDebugChrCreator> {
        (self.creator != 0).then(|| unsafe { &mut *(self.creator as *mut CSDebugChrCreator) })
    }

    /// Loading screen or title: the characters went with the world.
    pub fn forget_world(&mut self) {
        if !self.spawned.is_empty() || !self.pending.is_empty() || self.waiting.is_some() || !self.doomed.is_empty() {
            log(format!(
                "world unloaded: forgetting {} spawned, {} being removed, {} pending",
                self.spawned.len(),
                self.doomed.len(),
                self.pending.len() + self.waiting.is_some() as usize
            ));
        }
        self.release_boss_bars(|_| true);
        self.spawned.clear();
        self.doomed.clear();
        self.kept_hidden = 0;
        self.pending.clear();
        self.waiting = None;
        self.saved_point = None;
        // WorldChrMan is rebuilt with the world; look the creator up again.
        self.creator = 0;
        self.creator_checked = false;
    }

    /// Template from the INI, or a copy of the nearest living character.
    fn template_for(&self, cfg: &Config, world: &WorldChrMan, player: &PlayerView) -> Option<Template> {
        if cfg.npc_param_id > 0 {
            let think = if cfg.think_id > 0 {
                cfg.think_id
            } else {
                crate::catalog::think_of(cfg.npc_param_id as u32).map_or(cfg.npc_param_id, |t| t as i32)
            };
            // The maps' model (c0000 for human NPCs and invaders) and
            // CharaInitParam (their equipment and looks), unless set by hand.
            let defaults = crate::catalog::spawn_defaults(cfg.npc_param_id as u32);
            let chr_id = if cfg.chr_id > 0 {
                cfg.chr_id
            } else {
                defaults.map_or(Config::resolve_chr_id(cfg.npc_param_id, 0), |d| d.0 as i32)
            };
            let chara_init_id =
                if cfg.chara_init_id >= 0 { cfg.chara_init_id } else { defaults.map_or(-1, |d| d.1) };
            return Some(Template { chr_id, npc_param_id: cfg.npc_param_id, think_id: think, chara_init_id });
        }
        let mut best: Option<(f32, Template)> = None;
        for set in world.chr_sets.iter().flatten() {
            for c in set.characters() {
                if c as *const ChrIns as usize == player.ptr || c.npc_param_id <= 0 || c.modules.data.hp <= 0 {
                    continue;
                }
                // Enemies only: not players, ghosts or Torrent (not EnemyIns),
                // not neutral NPCs (team 0), spirit ashes (47) or the
                // player's own side.
                if c.as_subclass::<EnemyIns>().is_none() || matches!(c.team_type, 0 | 47) || c.team_type == player.team {
                    continue;
                }
                let d = dist(pos_of(c), player.pos);
                if d > COPY_RANGE || best.as_ref().is_some_and(|b| b.0 <= d) {
                    continue;
                }
                let think = c.as_subclass::<EnemyIns>().map_or(c.npc_param_id, |e| e.npc_think_param);
                best = Some((
                    d,
                    Template {
                        chr_id: if cfg.chr_id > 0 { cfg.chr_id } else { c.character_id as i32 },
                        npc_param_id: c.npc_param_id,
                        think_id: if cfg.think_id > 0 { cfg.think_id } else { think },
                        chara_init_id: cfg.chara_init_id,
                    },
                ));
            }
        }
        match best {
            Some((d, t)) => {
                log(format!("copying the nearest character ({d:.1} m): {t:?}"));
                Some(t)
            }
            None => {
                log("NpcParamId = 0 and no living enemy within 30 m to copy");
                crate::menu::notice("No enemy nearby");
                None
            }
        }
    }

    fn queue(&mut self, template: Template, mut cfg: Config, player: &PlayerView, now_seed: u64) {
        let alive = self.spawned.len() + self.pending.len() + self.waiting.is_some() as usize;
        let room = (cfg.max_spawned as usize).saturating_sub(alive);
        if room == 0 {
            log(format!("MaxSpawned = {} reached; remove some first", cfg.max_spawned));
            return;
        }
        if (cfg.count as usize) > room {
            log(format!("MaxSpawned = {}: spawning {room} of {}", cfg.max_spawned, cfg.count));
            cfg.count = room as u32;
        }
        let ahead = |d: f32| {
            [player.pos[0] + player.forward[0] * d, player.pos[1], player.pos[2] + player.forward[1] * d]
        };
        let center = match cfg.placement {
            Placement::Front | Placement::Random => ahead(cfg.distance),
            Placement::Player => player.pos,
            Placement::Target => player.target.unwrap_or_else(|| ahead(cfg.distance)),
            Placement::Saved => self.saved_point.unwrap_or_else(|| ahead(cfg.distance)),
        };
        let mut points = if cfg.placement == Placement::Random {
            let rng = self.rng.get_or_insert(Lcg(now_seed | 1));
            formation::random_positions(player.pos, cfg.distance, cfg.count, rng)
        } else {
            formation::positions(center, player.forward, cfg.count, cfg.formation)
        };
        for p in &mut points {
            p[1] += 0.5; // a little above the ground, as in phase 0
        }
        if let Some(t) = cfg.fight.team(cfg.group) {
            cfg.team = t;
        }
        for pos in points {
            let yaw = if cfg.face_player {
                formation::yaw_towards(pos, player.pos)
            } else {
                player.forward[0].atan2(player.forward[1])
            };
            self.pending.push(Request { template, cfg, pos, yaw, keep_id: 0 });
        }
        self.last = Some((template, cfg));
        self.recent.retain(|t| *t != template);
        self.recent.insert(0, template);
        self.recent.truncate(8);
        log(format!(
            "queued {} x {template:?} {:?}/{:?} at {:.1} m, ai {:?}, team {:?}",
            cfg.count, cfg.placement, cfg.formation, cfg.distance, cfg.ai, cfg.team
        ));
    }

    pub fn spawn_from_ini(&mut self, mut cfg: Config, world: &WorldChrMan, player: &PlayerView, seed: u64) {
        if self.creator == 0 {
            log("spawn: no CSDebugChrCreator in this game version / world");
            return;
        }
        // An ally (co-op summon) row stands still unless the game summons
        // it: its invader row on the ally side fights for the player. Its
        // own looks (CharaInitParam) stay.
        // (Only with the row's own AI: an AI set by hand is kept.)
        let own_ai = cfg.npc_param_id > 0
            && (cfg.think_id <= 0
                || crate::catalog::think_of(cfg.npc_param_id as u32).is_some_and(|t| t as i32 == cfg.think_id));
        // Whatever the side asked for: as in the game, it fights for the player.
        // With BuddyAi the ally row keeps its own AI: a co-op summon's AI
        // follows the player as a companion once it has a range (buddy.rs).
        let ally_row = cfg.npc_param_id > 0 && crate::catalog::is_ally_row(cfg.npc_param_id as u32);
        // BuddyAi on an ally row: born on its own team (2, a summon's: its AI
        // then follows the player), then put on the spirit-ash team (47) so
        // it fights the enemies (a summon sign's NPC only fights the targets
        // the summon system shares, and there is none here).
        if cfg.buddy_ai && ally_row && cfg.team == Team::AsSpawned {
            log(format!("buddy AI: ally {} spawned on its own team, then on the ally side", cfg.npc_param_id));
            cfg.team = Team::Ally;
        }
        if own_ai && !(cfg.buddy_ai && ally_row) {
            if let Some((id, think)) = crate::catalog::ally_stand_in(cfg.npc_param_id as u32) {
                let team = if cfg.team == Team::AsSpawned { Team::Ally } else { cfg.team };
                log(format!("ally {}: spawned as its invader row {id}, side {}", cfg.npc_param_id, team.name()));
                if cfg.chara_init_id < 0 {
                    cfg.chara_init_id = crate::catalog::spawn_defaults(cfg.npc_param_id as u32).map_or(-1, |d| d.1);
                }
                cfg.npc_param_id = id as i32;
                cfg.think_id = think as i32;
                cfg.team = team;
            }
        }
        // A human with no fighting version (Ranni: her rows sit and talk) put
        // on a fighting side gets a human spirit ash's AI, which fights with
        // the character's own equipment. (On the ally side with BuddyAi, it
        // spawns as that spirit ash below.)
        if cfg.npc_param_id > 0
            && matches!(cfg.team, Team::Raw(_) | Team::Ally)
            && cfg.chr_id <= 0
            && own_ai
            && crate::catalog::spawn_defaults(cfg.npc_param_id as u32).is_some_and(|d| d.0 == 0)
            && crate::catalog::role_tag(cfg.npc_param_id as u32).is_some_and(|r| matches!(r, "NPC" | "no combat"))
        {
            // On your side a human spirit ash's AI; as an enemy a human
            // invader's (a spirit ash's AI dies like one: the body dissolves,
            // and with NativeTweaks' Keep bodies the dissolve plays on).
            let think = if cfg.team == Team::Ally { BUDDY_HUMAN_THINK } else { INVADER_HUMAN_THINK };
            log(format!("npc {}: no fighting AI of its own, gets the AI {think}", cfg.npc_param_id));
            cfg.think_id = think;
        }
        // BuddyAi: a human ally spawns as a human spirit ash (its NpcParam and
        // AI: the game makes it follow the player as one) with the chosen
        // character's looks and equipment (CharaInitParam) and health.
        if cfg.buddy_ai && cfg.team == Team::Ally && cfg.npc_param_id > 0 && cfg.chr_id <= 0 && !ally_row {
            let id = cfg.npc_param_id as u32;
            if let Some((0, init)) = crate::catalog::spawn_defaults(id) {
                if cfg.chara_init_id < 0 {
                    cfg.chara_init_id = init;
                }
                if cfg.max_hp <= 0 {
                    cfg.max_hp = crate::catalog::hp_of(id).unwrap_or(0).max(0);
                }
                log(format!(
                    "buddy AI: npc {id} spawned as the spirit ash {BUDDY_HUMAN_THINK} with its looks (CharaInit {}) and health {}",
                    cfg.chara_init_id, cfg.max_hp
                ));
                cfg.npc_param_id = BUDDY_HUMAN_THINK;
                cfg.think_id = BUDDY_HUMAN_THINK;
            }
        }
        if let Some(t) = self.template_for(&cfg, world, player) {
            self.queue(t, cfg, player, seed);
        }
    }

    pub fn repeat_last(&mut self, player: &PlayerView, seed: u64) {
        match self.last {
            Some((t, cfg)) if self.creator != 0 => self.queue(t, cfg, player, seed),
            Some(_) => log("repeat: no creator"),
            None => log("repeat: nothing spawned yet"),
        }
    }

    /// One request per frame; the creator answers within a frame (15 ms).
    pub fn step_spawning(&mut self, world: &mut WorldChrMan) {
        let Some(creator) = self.creator() else {
            self.pending.clear();
            return;
        };
        let latest = game::last_created(creator);
        if let Some((since, before, req)) = self.waiting {
            if latest != 0 && latest != before {
                let chr = unsafe { &mut *(latest as *mut ChrIns) };
                self.adopt(chr, req);
                self.waiting = None;
            } else if since.elapsed() > SPAWN_TIMEOUT {
                log(format!("spawn timed out (10 s): {:?}; spawn flag {}", req.template, creator.spawn));
                creator.spawn = false;
                self.waiting = None;
            }
            return;
        }
        if self.pending.is_empty() {
            return;
        }
        let used = game::debug_set_used(world).unwrap_or(u32::MAX);
        if used >= world.debug_chr_set.capacity {
            log(format!(
                "debug ChrSet full ({used}/{}): dropping {} request(s); use Remove all",
                world.debug_chr_set.capacity,
                self.pending.len()
            ));
            self.pending.clear();
            return;
        }
        let req = self.pending.remove(0);
        let t = req.template;
        // The equipment page: created without some pieces. A human is always
        // created without the talismans of HEAVY_TALISMANS.
        if (req.cfg.equip_off != 0 || t.chr_id == 0) && t.chara_init_id >= 0 {
            self.set_equip_row(t.chara_init_id as u32, req.cfg.equip_off);
        }
        // The parts page: created with other model parts.
        if req.cfg.model_mask >= 0 && t.npc_param_id > 0 {
            self.set_mask_row(t.npc_param_id as u32, req.cfg.model_mask as u32);
        }
        // BuddyAi: the AI may read its row only when it is created.
        if req.cfg.buddy_ai && companion_side(&req.cfg, t.npc_param_id) && t.think_id > 0 {
            self.set_buddy_row(t.think_id as u32);
        }
        // BuddyAi: born on the spirit-ash team, as a spirit ash (the game may
        // pick a companion's leader from its NpcParam team when it creates it).
        if req.cfg.buddy_ai
            && req.cfg.team == Team::Ally
            && t.npc_param_id > 0
            && !crate::catalog::is_ally_row(t.npc_param_id as u32)
        {
            self.set_team_row(t.npc_param_id as u32);
        }
        game::request_spawn(
            creator,
            &SpawnArgs {
                // Humans (c0000) need a PlayerIns (body, face and equipment
                // from their CharaInitParam): the creator makes one when its
                // enemy type is not 0, else an EnemyIns, drawn as nothing.
                // Always the AI: the creator keeps the last value.
                manipulator: MANIP_AI,
                enemy_type: if t.chr_id == 0 {
                    if req.cfg.human_enemy_type >= 0 { req.cfg.human_enemy_type } else { 1 }
                } else {
                    0
                },
                chr_id: t.chr_id,
                npc_param_id: t.npc_param_id,
                think_id: t.think_id,
                chara_init_id: t.chara_init_id,
                pos: req.pos,
            },
        );
        self.waiting = Some((Instant::now(), latest, req));
    }

    /// Settings applied once, when the character appears.
    fn adopt(&mut self, chr: &mut ChrIns, req: Request) {
        let cfg = req.cfg;
        let data = &mut chr.modules.data;
        if cfg.max_hp > 0 {
            data.max_hp = cfg.max_hp;
        }
        data.hp = ((data.max_hp as i64 * cfg.hp_percent as i64) / 100).max(1) as i32;
        let last_hp = data.hp;
        set_yaw(chr, req.yaw);
        let ctrl = &chr.chr_ctrl;
        let orig_scale = [ctrl.scale_size_x, ctrl.scale_size_y, ctrl.scale_size_z];
        if cfg.scaling > 0 {
            chr.apply_speffect(cfg.scaling, true);
        }
        let id = if req.keep_id > 0 {
            req.keep_id
        } else {
            self.next_id += 1;
            self.next_id
        };
        let s = Spawned {
            id,
            handle: chr.field_ins_handle,
            template: req.template,
            cfg,
            spawn_pos: req.pos,
            spawn_yaw: req.yaw,
            origin_team: chr.team_type,
            dead: false,
            far_since: None,
            last_hp,
            orig_scale,
            scaling_checked: Some(Instant::now()),
            dead_since: None,
            alive_mask: None,
            mask_read: None,
            mask_tries: 0,
            fix: crate::bossfix::for_model(chr.character_id as i32),
            leap: Default::default(),
            leap_from: req.pos,
            marker_checked: None,
        };
        if cfg.research && self.probes_done < 2 {
            self.probes_done += 1;
            self.probes.push((chr.field_ins_handle, Instant::now(), 0, pos_of(chr), Vec::new()));
        }
        // Its class: humans need one with equipment parts (ChrAsm) to be drawn.
        let class = game::class_name_of(chr as *mut ChrIns as usize).unwrap_or_else(|| "?".to_string());
        log(format!(
            "spawned #{} ({class}): npc {} c{:04} team {} hp {}/{} at {:?} (asked {:?})",
            self.spawned.len() + 1,
            chr.npc_param_id,
            chr.character_id,
            chr.team_type,
            chr.modules.data.hp,
            chr.modules.data.max_hp,
            pos_of(chr),
            req.pos
        ));
        apply(chr, &s);
        // Only the boss variant (its own side): a boss spawned as an enemy, an
        // ally or an NPC has no boss bar.
        if cfg.boss_bar && cfg.team == Team::AsSpawned {
            if let Some(name) = crate::catalog::boss_bar_name(req.template.npc_param_id as u32) {
                self.claim_boss_bar(s.handle, name);
            }
        }
        self.spawned.push(s);
    }

    /// Shows a boss health bar for `handle` in a free slot of the game's
    /// (experimental: the slots the boss arenas' events use).
    fn claim_boss_bar(&mut self, handle: FieldInsHandle, name: i32) {
        use fromsoftware_shared::FromStatic;
        let Ok(fe) = (unsafe { eldenring::cs::CSFeManImp::instance_mut() }) else { return };
        let taken: Vec<usize> = self.boss_bars.iter().map(|b| b.0).collect();
        let Some(i) = (0..fe.boss_health_displays.len())
            .find(|i| {
                let d = &fe.boss_health_displays[*i];
                !taken.contains(i) && (d.field_ins_handle.is_empty() || d.fmg_id <= 0)
            })
        else {
            log("boss bar: no free slot (the game shows 3)");
            return;
        };
        let slot = &mut fe.boss_health_displays[i];
        self.boss_bars.push((i, handle, slot.fmg_id, slot.field_ins_handle));
        slot.fmg_id = name;
        slot.field_ins_handle = handle;
        slot.damage_taken = 0;
        log(format!("boss bar: slot {i}, name {name}"));
    }

    /// Gives back the boss bar slots whose character `gone` says is gone.
    fn release_boss_bars(&mut self, gone: impl Fn(&FieldInsHandle) -> bool) {
        use fromsoftware_shared::FromStatic;
        if self.boss_bars.is_empty() {
            return;
        }
        let fe = unsafe { eldenring::cs::CSFeManImp::instance_mut() }.ok();
        let mut fe = fe;
        self.boss_bars.retain(|(i, h, fmg, orig)| {
            if !gone(h) {
                return true;
            }
            if let Some(fe) = fe.as_deref_mut() {
                let slot = &mut fe.boss_health_displays[*i];
                // Only if the slot still shows ours (an event may have taken it).
                if slot.field_ins_handle == *h {
                    slot.fmg_id = *fmg;
                    slot.field_ins_handle = *orig;
                    slot.damage_taken = 0;
                }
            }
            false
        });
    }

    /// Spawns asked for and not created yet.
    pub fn queued(&self) -> usize {
        self.pending.len() + self.waiting.is_some() as usize
    }

    pub fn has_last(&self) -> bool {
        self.last.is_some()
    }

    /// Fight for every spawned character: each gets the team of its group
    /// (spawned again in place, so it picks new targets). Off: they keep
    /// their teams.
    pub fn apply_fight(&mut self, fight: Fight, world: &mut WorldChrMan) {
        let before = self.pending.len();
        let all = std::mem::take(&mut self.spawned);
        let mut kept = Vec::new();
        for mut s in all.into_iter().rev() {
            s.cfg.fight = fight;
            match fight.team(s.cfg.group) {
                Some(t) if t != s.cfg.team => {
                    if let Some(s) = self.change_team(s, t, world, true) {
                        kept.push(s);
                    }
                }
                _ => kept.push(s),
            }
        }
        kept.reverse();
        self.spawned = kept;
        log(format!("fight -> {fight:?}: {} spawned again in place", self.pending.len() - before));
    }

    pub fn set_ai_all(&mut self, ai: AiMode) {
        for s in &mut self.spawned {
            s.cfg.ai = ai;
        }
        if !self.spawned.is_empty() {
            log(format!("AI -> {ai:?} for {}", self.spawned.len()));
        }
    }

    /// New side for every spawned character. With `respawn`, living ones are
    /// spawned again where they stand (same facing and health %), so their AI
    /// starts without the player as a target; the old ones are removed.
    pub fn set_team_all(&mut self, team: Team, world: &mut WorldChrMan, respawn: bool) {
        if self.spawned.is_empty() {
            return;
        }
        if !respawn {
            for s in &mut self.spawned {
                s.cfg.team = team;
            }
            log(format!("team -> {team:?} for {}", self.spawned.len()));
            return;
        }
        let before = self.pending.len();
        let mut kept = Vec::new();
        // In reverse, so the requests (each put first) keep the list's order.
        let all = std::mem::take(&mut self.spawned);
        for s in all.into_iter().rev() {
            if world.chr_ins_by_handle_mut(&s.handle).is_none() {
                continue;
            }
            if let Some(s) = self.change_team(s, team, world, true) {
                kept.push(s);
            }
        }
        kept.reverse();
        self.spawned = kept;
        log(format!("team -> {team:?}: {} spawned again in place", self.pending.len() - before));
    }

    /// Allies follow the player: an active ally beyond `distance` metres for
    /// FOLLOW_AFTER is moved behind the player (no loading, so no hitch; the
    /// 1.0.0 test build spawned it again and hitched). Its home point (where
    /// it goes back to without a target) moves too. Their AI does not walk
    /// after the player: writing the home point every 0.5 s did nothing in
    /// game. One per frame; 0 = off.
    ///
    /// 1.0.0-beta: every FOLLOW_NUDGE the home point (both places that hold
    /// it) of each active ally farther than FOLLOW_NEAR is set behind the
    /// player, so its AI walks after the player when it has no target. One
    /// left beyond `distance` is only moved while it is behind the player (out
    /// of sight), never in front of the player's eyes.
    /// Does for the spawned bosses what their map's events would (bossfix):
    /// Radahn's meteor leap comes down again, the Tibia Mariner gets the
    /// SpEffect that spaces out his teleports.
    pub fn boss_fixes(&mut self, world: &mut WorldChrMan, player: &PlayerView) {
        use crate::bossfix::{lands_on_player, missing_marker, LeapStep};
        let now = Instant::now();
        let mut lines = Vec::new();
        for s in self.spawned.iter_mut() {
            if s.dead || (s.fix.leap.is_none() && s.fix.marker.is_none()) {
                continue;
            }
            let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) else { continue };
            if chr.modules.data.hp <= 0 {
                continue;
            }
            if let Some(m) = s.fix.marker {
                if s.marker_checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                    s.marker_checked = Some(now);
                    let missing = {
                        let fx = chr.special_effect.as_ref();
                        missing_marker(&m, |id| fx.entries().any(|e| e.param_id == id))
                    };
                    if let Some(id) = missing {
                        chr.apply_speffect(id, true);
                        lines.push(format!("npc {}: given SpEffect {id} (its map's, spaces out its teleports)", s.template.npc_param_id));
                    }
                }
            }
            let Some(leap) = s.fix.leap else { continue };
            let has = chr.special_effect.as_ref().entries().any(|e| e.param_id == leap.trigger);
            match s.leap.step(has, now, leap.delay) {
                LeapStep::Nothing => {}
                LeapStep::Started => {
                    s.leap_from = pos_of(chr);
                    chr.debug_flags.set_character_disabled(true);
                    // Held at once (apply holds it every frame while airborne).
                    chr.debug_flags.set_disabled_updates(true);
                    lines.push(format!(
                        "npc {}: leap (SpEffect {}) at {:?}, comes down in {:.1} s",
                        s.template.npc_param_id,
                        leap.trigger,
                        s.leap_from,
                        leap.delay.as_secs_f32()
                    ));
                }
                LeapStep::Land => {
                    let on_player = lands_on_player(s.cfg.team);
                    let to = if on_player { player.pos } else { s.leap_from };
                    let yaw = if on_player { formation::yaw_towards(s.leap_from, player.pos) } else { s.spawn_yaw };
                    teleport(chr, to);
                    set_yaw(chr, yaw);
                    chr.debug_flags.set_character_disabled(false);
                    chr.debug_flags.set_disabled_updates(s.cfg.ai == AiMode::Paused);
                    chr.modules.event.request_animation_id = leap.land_anim;
                    if leap.land_speffect > 0 {
                        chr.apply_speffect(leap.land_speffect, true);
                    }
                    lines.push(format!(
                        "npc {}: comes down {} at {to:?} (animation {})",
                        s.template.npc_param_id,
                        if on_player { "on the player" } else { "where it jumped" },
                        leap.land_anim
                    ));
                }
            }
        }
        for l in lines {
            log(l);
        }
    }

    pub fn follow(&mut self, world: &mut WorldChrMan, player: &PlayerView, distance: f32) {
        if distance <= 0.0 {
            return;
        }
        let behind_player = |i: usize| {
            let f = player.forward;
            let side = (i % 5) as f32 - 2.0;
            [
                player.pos[0] - f[0] * 2.5 + f[1] * side * 1.2,
                player.pos[1] + 0.3,
                player.pos[2] - f[1] * 2.5 - f[0] * side * 1.2,
            ]
        };
        if self.follow_nudged.is_none_or(|t| t.elapsed() >= FOLLOW_NUDGE) {
            self.follow_nudged = Some(Instant::now());
            let log_now = self.follow_logged.is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
            let mut report = Vec::new();
            for (i, s) in self.spawned.iter().enumerate() {
                if s.cfg.team != Team::Ally || s.cfg.ai != AiMode::Active || s.dead {
                    continue;
                }
                let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) else { continue };
                if chr.modules.data.hp <= 0 {
                    continue;
                }
                let d = dist(pos_of(chr), player.pos);
                if d > FOLLOW_NEAR {
                    let n = set_home(chr, behind_player(i));
                    report.push(format!("{} {d:.0} m ({n} places)", s.template.npc_param_id));
                }
            }
            if log_now && !report.is_empty() {
                self.follow_logged = Some(Instant::now());
                log(format!("follow: home point behind the player for {}", report.join(", ")));
            }
        }
        let mut back = None;
        for (i, s) in self.spawned.iter_mut().enumerate() {
            let ally = s.cfg.team == Team::Ally && s.cfg.ai == AiMode::Active && !s.dead;
            // Far, and behind the player (the player looks away from it).
            let far = ally
                && world.chr_ins_by_handle_mut(&s.handle).is_some_and(|c| {
                    let p = pos_of(c);
                    let d = dist(p, player.pos);
                    let to = [(p[0] - player.pos[0]) / d.max(0.1), (p[2] - player.pos[2]) / d.max(0.1)];
                    let ahead = to[0] * player.forward[0] + to[1] * player.forward[1];
                    c.modules.data.hp > 0 && d > distance && ahead < -0.3
                });
            if !far {
                s.far_since = None;
                continue;
            }
            let since = *s.far_since.get_or_insert_with(Instant::now);
            if back.is_none() && since.elapsed() >= FOLLOW_AFTER {
                back = Some(i);
            }
        }
        let Some(i) = back else { return };
        let s = &mut self.spawned[i];
        s.far_since = None;
        let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) else { return };
        let from = pos_of(chr);
        // Behind the player, side by side.
        let f = player.forward;
        let pos = behind_player(i);
        let yaw = f[0].atan2(f[1]);
        let (holds_home, held) = move_with_home(chr, pos, yaw);
        s.spawn_pos = pos;
        s.spawn_yaw = yaw;
        log(format!(
            "follow: npc {} was {:.0} m away behind the player, moved behind the player; home point {}",
            s.template.npc_param_id,
            dist(from, player.pos),
            if holds_home {
                "moved too".to_string()
            } else {
                format!("left (+0x80 holds {held:?}, the character was at {from:?})")
            }
        ));
    }

    /// Experimental (BuddyAi): living allies get the companion bit, and their
    /// AI rows isBuddyAI = 1; rows no living or queued ally uses, or all of
    /// them when off, get their own value back. (The row is shared: a map
    /// character with the same AI gets it too meanwhile.)
    pub fn buddy_ai(&mut self, world: &mut WorldChrMan, on: bool) {
        self.restore_team_rows();
        self.restore_mask_rows();
        self.restore_equip_rows();
        let mut want: Vec<u32> = Vec::new();
        if on {
            for s in &self.spawned {
                if !companion_side(&s.cfg, s.template.npc_param_id) || s.dead {
                    continue;
                }
                if s.template.think_id > 0 {
                    want.push(s.template.think_id as u32);
                }
                if let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) {
                    let flag = (chr as *mut ChrIns as usize + BUDDY_FLAG_OFFSET) as *mut u8;
                    unsafe {
                        if *flag & BUDDY_FLAG_BIT == 0 {
                            *flag |= BUDDY_FLAG_BIT;
                            log(format!("buddy AI: npc {} gets the companion bit", s.template.npc_param_id));
                        }
                    }
                }
            }
            want.extend(
                self.pending
                    .iter()
                    .chain(self.waiting.as_ref().map(|w| &w.2))
                    .filter(|r| companion_side(&r.cfg, r.template.npc_param_id) && r.template.think_id > 0)
                    .map(|r| r.template.think_id as u32),
            );
            want.sort();
            want.dedup();
        }
        if want.is_empty() && self.buddy_rows.is_empty() {
            return;
        }
        use eldenring::cs::{NpcThinkParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        self.buddy_rows.retain(|(id, orig)| {
            if want.contains(id) {
                return true;
            }
            if let Some(r) = repo.get_mut::<NpcThinkParam>(*id) {
                r.set_is_buddy_ai(*orig);
            }
            log(format!("buddy AI: think {id} back to isBuddyAI {orig}"));
            false
        });
        for id in want {
            self.set_buddy_row(id);
        }
    }

    /// Gives a NpcParam row the spirit-ash team (once; its own team is kept).
    fn set_team_row(&mut self, id: u32) {
        use eldenring::cs::{NpcParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        if self.team_rows.iter().any(|r| r.0 == id) {
            return;
        }
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        if let Some(r) = repo.get_mut::<NpcParam>(id) {
            let orig = r.team_type();
            r.set_team_type(TEAM_PLAYER_SIDE);
            self.team_rows.push((id, orig));
            log(format!("buddy AI: NpcParam {id} team {orig} -> {TEAM_PLAYER_SIDE} for the spawn"));
        }
    }

    /// Leaves pieces out of a CharaInitParam row for a spawn (its own kept).
    fn set_equip_row(&mut self, id: u32, off: u16) {
        use eldenring::cs::{CharaInitParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        let Some(r) = repo.get_mut::<CharaInitParam>(id) else { return };
        if !self.equip_rows.iter().any(|e| e.0 == id) {
            let mut own = [0i32; EQUIP_FIELDS];
            for (f, v) in own.iter_mut().enumerate() {
                *v = equip_get(r, f);
            }
            self.equip_rows.push((id, own));
        }
        let own = self.equip_rows.iter().find(|e| e.0 == id).map(|e| e.1).unwrap_or([0; EQUIP_FIELDS]);
        for f in 0..EQUIP_FIELDS {
            let heavy = equip_field_slot(f) == 9 && HEAVY_TALISMANS.contains(&own[f]);
            equip_set(r, f, if heavy || off & (1 << equip_field_slot(f)) != 0 { -1 } else { own[f] });
        }
        log(format!("equipment: CharaInitParam {id} without {off:#06x} for the spawn"));
    }

    /// Gives CharaInitParam rows their own pieces back once no queued spawn
    /// needs them left out.
    fn restore_equip_rows(&mut self) {
        if self.equip_rows.is_empty() {
            return;
        }
        let queued: Vec<u32> = self
            .pending
            .iter()
            .chain(self.waiting.as_ref().map(|w| &w.2))
            .filter(|r| r.cfg.equip_off != 0 || r.template.chr_id == 0)
            .map(|r| r.template.chara_init_id.max(0) as u32)
            .collect();
        use eldenring::cs::{CharaInitParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        self.equip_rows.retain(|(id, own)| {
            if queued.contains(id) {
                return true;
            }
            if let Some(r) = repo.get_mut::<CharaInitParam>(*id) {
                for (f, v) in own.iter().enumerate() {
                    equip_set(r, f, *v);
                }
            }
            log(format!("equipment: CharaInitParam {id} back to its own pieces"));
            false
        });
    }

    /// Gives a NpcParam row other model parts for a spawn (its own kept).
    fn set_mask_row(&mut self, id: u32, mask: u32) {
        use eldenring::cs::{NpcParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        let Some(r) = repo.get_mut::<NpcParam>(id) else { return };
        if !self.mask_rows.iter().any(|m| m.0 == id) {
            self.mask_rows.push((id, crate::catalog::npc_mask(r)));
        }
        set_row_mask(r, mask);
        log(format!("parts: NpcParam {id} model parts {mask:#010x} for the spawn"));
    }

    /// Gives NpcParam rows their own model parts back once no queued spawn
    /// needs other ones.
    fn restore_mask_rows(&mut self) {
        if self.mask_rows.is_empty() {
            return;
        }
        let queued: Vec<u32> = self
            .pending
            .iter()
            .chain(self.waiting.as_ref().map(|w| &w.2))
            .filter(|r| r.cfg.model_mask >= 0)
            .map(|r| r.template.npc_param_id as u32)
            .collect();
        use eldenring::cs::{NpcParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        self.mask_rows.retain(|(id, orig)| {
            if queued.contains(id) {
                return true;
            }
            if let Some(r) = repo.get_mut::<NpcParam>(*id) {
                set_row_mask(r, *orig);
            }
            log(format!("parts: NpcParam {id} model parts back to {orig:#010x}"));
            false
        });
    }

    /// Gives NpcParam rows their own team back once no queued spawn needs
    /// them (the characters keep the team they were created with).
    fn restore_team_rows(&mut self) {
        if self.team_rows.is_empty() {
            return;
        }
        let queued: Vec<u32> = self
            .pending
            .iter()
            .chain(self.waiting.as_ref().map(|w| &w.2))
            .map(|r| r.template.npc_param_id as u32)
            .collect();
        use eldenring::cs::{NpcParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        self.team_rows.retain(|(id, orig)| {
            if queued.contains(id) {
                return true;
            }
            if let Some(r) = repo.get_mut::<NpcParam>(*id) {
                r.set_team_type(*orig);
            }
            log(format!("buddy AI: NpcParam {id} team back to {orig}"));
            false
        });
    }

    /// Gives an AI row isBuddyAI = 1 (once; its own value is kept).
    fn set_buddy_row(&mut self, id: u32) {
        use eldenring::cs::{NpcThinkParam, SoloParamRepository};
        use fromsoftware_shared::FromStatic;
        if self.buddy_rows.iter().any(|r| r.0 == id) {
            return;
        }
        let Ok(repo) = (unsafe { SoloParamRepository::instance_mut() }) else { return };
        if let Some(r) = repo.get_mut::<NpcThinkParam>(id) {
            let orig = r.is_buddy_ai();
            r.set_is_buddy_ai(1);
            self.buddy_rows.push((id, orig));
            log(format!("buddy AI: think {id} isBuddyAI {orig} -> 1"));
        }
    }

    /// Research probe: 3 s after spawning, list the places holding the spawn
    /// point (Havok or map-local); then move the character 4 m away and, 1.5 s
    /// later, keep the places that still hold the old point: candidates for
    /// the point its AI goes back to. `local_offset` = Havok - map-local.
    pub fn probe_tick(&mut self, world: &mut WorldChrMan, local_offset: [f32; 3]) {
        let mut done = Vec::new();
        for (i, (handle, at, stage, spawn, found)) in self.probes.iter_mut().enumerate() {
            let Some(chr) = world.chr_ins_by_handle_mut(handle) else {
                done.push(i);
                continue;
            };
            let ptr = chr as *mut ChrIns as usize;
            let local = [spawn[0] - local_offset[0], spawn[1] - local_offset[1], spawn[2] - local_offset[2]];
            match *stage {
                0 if at.elapsed() > Duration::from_secs(3) => {
                    let ai = chr.as_subclass::<EnemyIns>().map_or(0, |e| e.com_manipulator);
                    let t0 = Instant::now();
                    *found = game::probe_positions(ptr, ai, &[("havok", *spawn), ("local", local)]);
                    log(format!("probe took {} ms", t0.elapsed().as_millis()));
                    log(format!(
                        "probe npc {}: spawn {spawn:?} (local {local:?}), now {:?}; {} places: {}",
                        chr.npc_param_id,
                        pos_of(chr),
                        found.len(),
                        found.iter().map(|f| format!("{} {}", f.0, f.2)).collect::<Vec<_>>().join(", ")
                    ));
                    let p = pos_of(chr);
                    teleport(chr, [p[0] + 4.0, p[1] + 0.3, p[2]]);
                    *stage = 1;
                    *at = Instant::now();
                }
                1 if at.elapsed() > Duration::from_millis(1500) => {
                    let now = pos_of(chr);
                    let kept: Vec<String> = found
                        .iter()
                        .filter(|f| {
                            let t = if f.2 == "havok" { *spawn } else { local };
                            game::read_vec(f.1).is_some_and(|v| (0..3).all(|k| (v[k] - t[k]).abs() <= 0.3))
                        })
                        .map(|f| format!("{} {}", f.0, f.2))
                        .collect();
                    log(format!(
                        "probe npc {}: moved to {now:?}; still holding the spawn point: {}",
                        chr.npc_param_id,
                        if kept.is_empty() { "none".to_string() } else { kept.join(", ") }
                    ));
                    done.push(i);
                }
                _ => {}
            }
        }
        for i in done.into_iter().rev() {
            self.probes.remove(i);
        }
    }

    /// One row per spawned character, for the talk menu's list.
    pub fn rows(&self, world: &mut WorldChrMan) -> Vec<SpawnedRow> {
        let mut rows: Vec<SpawnedRow> = self.spawned
            .iter()
            .map(|s| {
                let chr = world.chr_ins_by_handle_mut(&s.handle);
                // What maintain found (rows are built every frame).
                let mask = s.alive_mask;
                let (hp, max_hp) = chr.map_or((0, 0), |c| (c.modules.data.hp, c.modules.data.max_hp));
                SpawnedRow {
                    id: s.id,
                    template: s.template,
                    mask,
                    equip_off: s.cfg.equip_off,
                    hp,
                    max_hp,
                    dead: s.dead || hp <= 0,
                    ai: s.cfg.ai,
                    team: s.cfg.team,
                    group: s.cfg.group,
                }
            })
            .collect();
        // One being spawned again (side, parts, equipment changed) keeps its
        // row meanwhile: the talk menu's pages of it stay.
        for r in self.pending.iter().chain(self.waiting.as_ref().map(|w| &w.2)) {
            if r.keep_id > 0 && !rows.iter().any(|x| x.id == r.keep_id) {
                rows.push(SpawnedRow {
                    id: r.keep_id,
                    template: r.template,
                    mask: None,
                    equip_off: r.cfg.equip_off,
                    hp: 0,
                    max_hp: 0,
                    dead: false,
                    ai: r.cfg.ai,
                    team: r.cfg.team,
                    group: r.cfg.group,
                });
            }
        }
        rows
    }

    /// An action on one spawned character (by Spawned::id).
    pub fn act_one(&mut self, id: u32, act: OneAct, world: &mut WorldChrMan, player: &PlayerView, respawn: bool) {
        let Some(i) = self.spawned.iter().position(|s| s.id == id) else {
            log(format!("one: #{id} is no longer spawned"));
            return;
        };
        let npc = self.spawned[i].template.npc_param_id;
        match act {
            OneAct::NextAi => {
                let s = &mut self.spawned[i];
                s.cfg.ai = s.cfg.ai.next();
                log(format!("one: npc {npc} #{id} AI -> {:?}", s.cfg.ai));
            }
            OneAct::NextGroup => {
                let mut s = self.spawned.remove(i);
                s.cfg.group = crate::config::next_group(s.cfg.group);
                let group = s.cfg.group;
                let team = s.cfg.fight.team(group).unwrap_or(s.cfg.team);
                let s = if team != s.cfg.team { self.change_team(s, team, world, true) } else { Some(s) };
                if let Some(s) = s {
                    self.spawned.insert(i, s);
                }
                log(format!("one: npc {npc} #{id} group -> {}", crate::config::group_name(group)));
            }
            OneAct::NextTeam => {
                let s = self.spawned.remove(i);
                let team = s.cfg.team.next();
                let s = self.change_team(s, team, world, respawn);
                if let Some(s) = s {
                    self.spawned.insert(i, s);
                }
                log(format!("one: npc {npc} #{id} side -> {team:?}"));
            }
            OneAct::Heal => {
                let s = &self.spawned[i];
                match world.chr_ins_by_handle_mut(&s.handle) {
                    Some(chr) if !s.dead && chr.modules.data.hp > 0 => {
                        chr.modules.data.hp = chr.modules.data.max_hp;
                        log(format!("one: npc {npc} #{id} healed"));
                    }
                    found => {
                        // Dead: spawned again where it appeared.
                        let s = self.spawned.remove(i);
                        if let Some(chr) = found {
                            hide(chr);
                            self.doomed.push((s.handle, Instant::now()));
                        }
                        self.pending.insert(
                            0,
                            Request { template: s.template, cfg: s.cfg, pos: s.spawn_pos, yaw: s.spawn_yaw, keep_id: s.id },
                        );
                        log(format!("one: npc {npc} #{id} was dead, spawned again"));
                    }
                }
            }
            OneAct::Bring => {
                let s = &mut self.spawned[i];
                let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) else { return };
                let f = player.forward;
                let pos = [player.pos[0] + f[0] * 3.0, player.pos[1] + 0.3, player.pos[2] + f[1] * 3.0];
                let yaw = formation::yaw_towards(pos, player.pos);
                move_with_home(chr, pos, yaw);
                s.spawn_pos = pos;
                s.spawn_yaw = yaw;
                s.far_since = None;
                log(format!("one: npc {npc} #{id} brought in front of the player"));
            }
            OneAct::TogglePart(n) => {
                // The model builds its parts when it is created: it is spawned
                // again in place with the new ones (its NpcParam row holds
                // them only while it is created).
                let Some(chr) = world.chr_ins_by_handle_mut(&self.spawned[i].handle) else { return };
                let Some(m) = model_mask(chr) else {
                    log(format!("one: npc {npc} #{id}: its model's parts were not found"));
                    return;
                };
                let new = m ^ (1 << (n as u32 & 31));
                let s = self.spawned.remove(i);
                let mut changed = s.cfg;
                changed.model_mask = new as i64;
                let team = s.cfg.team;
                if let Some(back) = self.respawn_with(s, changed, world) {
                    self.spawned.insert(i, back);
                }
                let _ = team;
                log(format!("one: npc {npc} #{id} model parts {m:#010x} -> {new:#010x}: spawned again"));
            }
            OneAct::ToggleEquip(n) => {
                // Spawned again in place without (or with) that piece: its
                // CharaInitParam row leaves it out only while it is created.
                let s = self.spawned.remove(i);
                let mut changed = s.cfg;
                changed.equip_off ^= 1 << (n as u16 & 15);
                let off = changed.equip_off;
                if let Some(back) = self.respawn_with(s, changed, world) {
                    self.spawned.insert(i, back);
                }
                log(format!("one: npc {npc} #{id} equipment left out {off:#06x}: spawned again"));
            }
            OneAct::Info => {}
            OneAct::Remove => {
                let s = self.spawned.remove(i);
                if let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) {
                    hide(chr);
                    self.doomed.push((s.handle, Instant::now()));
                }
                log(format!("one: npc {npc} #{id} removed, {} left", self.spawned.len()));
            }
        }
    }

    /// New side for one character: with `respawn` (and alive) it is spawned
    /// again in place (None returned; the new one gets a new id).
    /// Spawns a living character again in place with other settings (its
    /// health kept); a dead or lost one just takes them.
    fn respawn_with(&mut self, mut s: Spawned, cfg: Config, world: &mut WorldChrMan) -> Option<Spawned> {
        let alive = world.chr_ins_by_handle_mut(&s.handle).filter(|c| !s.dead && c.modules.data.hp > 0);
        let Some(chr) = alive else {
            s.cfg = cfg;
            return Some(s);
        };
        let pos = pos_of(chr);
        let q = chr.modules.physics.orientation;
        let f = formation::forward_of([q.0, q.1, q.2, q.3]);
        let data = &chr.modules.data;
        let mut cfg = cfg;
        cfg.hp_percent = ((data.hp as i64 * 100) / data.max_hp.max(1) as i64).clamp(1, 100) as u32;
        hide(chr);
        self.doomed.push((s.handle, Instant::now()));
        self.pending.insert(
            0,
            Request { template: s.template, cfg, pos: [pos[0], pos[1] + 0.2, pos[2]], yaw: f[0].atan2(f[1]), keep_id: s.id },
        );
        None
    }

    fn change_team(&mut self, mut s: Spawned, team: Team, world: &mut WorldChrMan, respawn: bool) -> Option<Spawned> {
        let alive = world.chr_ins_by_handle_mut(&s.handle).filter(|c| !s.dead && c.modules.data.hp > 0);
        let (Some(chr), true) = (alive, respawn) else {
            s.cfg.team = team;
            return Some(s);
        };
        let pos = pos_of(chr);
        let q = chr.modules.physics.orientation;
        let f = formation::forward_of([q.0, q.1, q.2, q.3]);
        let data = &chr.modules.data;
        let pct = ((data.hp as i64 * 100) / data.max_hp.max(1) as i64).clamp(1, 100) as u32;
        let mut cfg = s.cfg;
        cfg.team = team;
        cfg.hp_percent = pct;
        hide(chr);
        self.doomed.push((s.handle, Instant::now()));
        // Before any other request, so it comes back at once.
        self.pending.insert(
            0,
            Request { template: s.template, cfg, pos: [pos[0], pos[1] + 0.2, pos[2]], yaw: f[0].atan2(f[1]), keep_id: s.id },
        );
        None
    }

    pub fn cycle_ai(&mut self) {
        let Some(first) = self.spawned.first() else { return };
        let next = first.cfg.ai.next();
        for s in &mut self.spawned {
            s.cfg.ai = next;
        }
        log(format!("AI -> {next:?} for {}", self.spawned.len()));
    }

    pub fn toggle_team(&mut self, world: &mut WorldChrMan, respawn: bool) {
        let Some(first) = self.spawned.first() else { return };
        let next = first.cfg.team.next();
        self.set_team_all(next, world, respawn);
    }

    /// Living characters: full health, back to where they appeared. Dead or
    /// lost ones: hidden and spawned again with the same settings.
    pub fn reset_all(&mut self, world: &mut WorldChrMan) {
        let mut respawn = Vec::new();
        let mut doomed = Vec::new();
        let mut healed = 0;
        self.spawned.retain(|s| {
            match world.chr_ins_by_handle_mut(&s.handle) {
                Some(chr) if !s.dead && chr.modules.data.hp > 0 => {
                    let data = &mut chr.modules.data;
                    data.hp = data.max_hp;
                    teleport(chr, s.spawn_pos);
                    set_yaw(chr, s.spawn_yaw);
                    healed += 1;
                    true
                }
                found => {
                    if let Some(chr) = found {
                        hide(chr);
                        doomed.push((s.handle, Instant::now()));
                    }
                    respawn.push(Request { template: s.template, cfg: s.cfg, pos: s.spawn_pos, yaw: s.spawn_yaw, keep_id: s.id });
                    false
                }
            }
        });
        log(format!("reset: {healed} healed and moved back, {} spawned again", respawn.len()));
        self.pending.extend(respawn);
        self.doomed.extend(doomed);
    }

    pub fn remove_last(&mut self, world: &mut WorldChrMan) {
        let Some(s) = self.spawned.pop() else { return };
        if let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) {
            hide(chr);
            self.doomed.push((s.handle, Instant::now()));
        }
        log(format!(
            "removed #{}, {} left",
            self.spawned.len() + 1,
            self.spawned.len()
        ));
    }

    pub fn remove_all(&mut self, world: &mut WorldChrMan) {
        let n = self.spawned.len();
        for s in self.spawned.drain(..) {
            if let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) {
                hide(chr);
                self.doomed.push((s.handle, Instant::now()));
            }
        }
        self.pending.clear();
        self.waiting = None;
        log(format!(
            "removed all ({n}); debug ChrSet {:?} of {}",
            game::debug_set_used(world),
            world.debug_chr_set.capacity
        ));
    }

    /// Destroys removed characters once they have been hidden for a second,
    /// so nothing in the game still points at them when they go.
    fn destroy_doomed(&mut self, world: &mut WorldChrMan, destroy: bool) {
        let wait = Duration::from_secs(1);
        if !self.doomed.iter().any(|(_, t)| t.elapsed() > wait) {
            return;
        }
        let mut ready = Vec::new();
        self.doomed.retain(|(h, t)| {
            if ready.len() < DESTROY_PER_FRAME && t.elapsed() > wait {
                ready.push(*h);
                false
            } else {
                true
            }
        });
        let (mut destroyed, mut kept) = (0, 0);
        for h in ready {
            let Some(chr) = world.chr_ins_by_handle_mut(&h) else { continue };
            let ptr = chr as *mut ChrIns as usize;
            if !destroy || self.lookup == 0 {
                kept += 1;
                continue;
            }
            if let Some(c) = self.creator() {
                if game::last_created(c) == ptr {
                    c.last_created_chr = None;
                }
            }
            match game::destroy_debug_chr(world, ptr, self.lookup) {
                Ok(()) => destroyed += 1,
                Err(e) => {
                    log(format!("could not destroy a removed character ({e}); it stays hidden"));
                    kept += 1;
                }
            }
        }
        self.kept_hidden += kept;
        self.run_destroyed += destroyed;
        self.run_kept += kept;
        if self.doomed.is_empty() {
            log(format!(
                "destroyed {}, kept hidden {} (total kept {}); debug ChrSet {:?} of {}; map characters {}",
                self.run_destroyed,
                self.run_kept,
                self.kept_hidden,
                game::debug_set_used(world),
                world.debug_chr_set.capacity,
                game::map_chr_summary(world)
            ));
            self.run_destroyed = 0;
            self.run_kept = 0;
        }
    }

    /// Settings that hold every frame, and a short summary every 5 s.
    pub fn maintain(&mut self, world: &mut WorldChrMan, destroy: bool, keep_bodies: bool) {
        if !self.boss_bars.is_empty() {
            let alive: Vec<FieldInsHandle> = self.spawned.iter().filter(|s| !s.dead).map(|s| s.handle).collect();
            self.release_boss_bars(|h| !alive.contains(h));
        }
        self.destroy_doomed(world, destroy);
        let summary = !self.spawned.is_empty()
            && self.last_summary.is_none_or(|t| t.elapsed() > Duration::from_secs(5));
        let mut lines = Vec::new();
        self.spawned.retain_mut(|s| {
            let Some(chr) = world.chr_ins_by_handle_mut(&s.handle) else {
                lines.push(format!("npc {}: no longer in the world, dropped", s.template.npc_param_id));
                return false;
            };
            let hp = chr.modules.data.hp;
            if hp <= 0 {
                if !s.dead {
                    s.dead = true;
                    s.dead_since = Some(Instant::now());
                    lines.push(format!("npc {}: died (Reset spawns it again)", s.template.npc_param_id));
                    // An NPC's death (teams 26, 28, 0) fades the body out;
                    // with NativeTweaks' Keep bodies it stays but the fade
                    // dust plays on and on. Dead, it is on the enemy team, so
                    // the game treats its death as an enemy's.
                    if keep_bodies && matches!(chr.team_type, 26 | 28 | 0) {
                        lines.push(format!("npc {}: dead NPC (team {}) put on the enemy team", s.template.npc_param_id, chr.team_type));
                        chr.team_type = crate::config::TEAM_ENEMY;
                    }
                    // NPC rows carry SpEffects of their own (Blaidd's NPC
                    // row: 9642, 18699, 4300, 14566, 440 in slots 16-29); one
                    // of them fades the body out on death, again and again
                    // when Keep bodies keeps it. Dead, it loses them.
                    let removed = if keep_bodies { remove_row_speffects(chr, s.template.npc_param_id) } else { Vec::new() };
                    if !removed.is_empty() {
                        lines.push(format!("npc {}: dead, its row's SpEffects {removed:?} removed", s.template.npc_param_id));
                    }
                }
                // Dead bodies stay off: the game's own death (it fades away).
                if keep_bodies && s.dead_since.is_some_and(|t| t.elapsed() > BODY_TIME) {
                    // Its body stays where it fell, frozen: without the event
                    // of its own place the game plays its death fade again and
                    // again (bosses each time they are drawn anew, about 12
                    // steps away; human NPCs such as Blaidd all the time).
                    s.dead_since = None;
                    chr.debug_flags.set_disabled_updates(true);
                    lines.push(format!("npc {}: dead, body frozen in place", s.template.npc_param_id));
                    // Its death animation hides most of its parts (Malenia
                    // keeps one piece, meant to fade away): frozen, once its
                    // fall is over, it gets the parts it had alive, once
                    // (putting them back every frame fought the game: the
                    // model was built again each frame and the game slowed;
                    // freezing it as soon as they changed left it mid-fall).
                    if let Some(m) = s.alive_mask {
                        if model_mask(chr).is_some_and(|n| n != m) && restore_parts(chr, m) {
                            lines.push(format!("npc {}: dead, its model parts {m:#010x} put back", s.template.npc_param_id));
                        }
                    }
                }
                return true;
            }
            // Its parts while alive: right after it is created the model is
            // not built yet, so they are looked for until found (not every
            // frame: see Spawned::mask_read).
            if s.alive_mask.is_none()
                && s.mask_tries < MASK_TRIES
                && s.mask_read.is_none_or(|t| t.elapsed() >= MASK_EVERY)
            {
                s.mask_read = Some(Instant::now());
                s.mask_tries += 1;
                s.alive_mask = model_mask(chr);
            }
            let mut hp = hp;
            if s.cfg.damage_taken != 100 && hp < s.last_hp {
                // Scale what it lost since the last frame.
                let lost = (s.last_hp - hp) as i64;
                let scaled = lost * s.cfg.damage_taken as i64 / 100;
                hp = (s.last_hp as i64 - scaled).clamp(1, chr.modules.data.max_hp as i64) as i32;
                chr.modules.data.hp = hp;
            }
            s.last_hp = hp;
            if s.cfg.scaling > 0 && s.scaling_checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                s.scaling_checked = Some(Instant::now());
                let id = s.cfg.scaling;
                if !chr.special_effect.as_ref().entries().any(|e| e.param_id == id) {
                    chr.apply_speffect(id, true);
                }
            }
            if s.cfg.infinite_hp && hp <= chr.modules.data.max_hp / 10 {
                chr.modules.data.hp = chr.modules.data.max_hp;
            }
            apply(chr, s);
            if summary {
                lines.push(format!(
                    "  npc {} c{:04}: hp {}/{} team {} {:?} at {:?}",
                    s.template.npc_param_id,
                    chr.character_id,
                    chr.modules.data.hp,
                    chr.modules.data.max_hp,
                    chr.team_type,
                    s.cfg.ai,
                    pos_of(chr)
                ));
            }
            true
        });
        if summary {
            self.last_summary = Some(Instant::now());
            lines.insert(
                0,
                format!(
                    "{} spawned, {} kept hidden; debug ChrSet {:?} of {}; map characters {}",
                    self.spawned.len(),
                    self.kept_hidden,
                    game::debug_set_used(world),
                    world.debug_chr_set.capacity,
                    game::map_chr_summary(world)
                ),
            );
        }
        for l in lines {
            log(l);
        }
    }
}

fn apply(chr: &mut ChrIns, s: &Spawned) {
    let f = &mut chr.debug_flags;
    // Out of sight in a leap: held as its map's event holds it (no AI, no
    // animation) until it comes down.
    f.set_disabled_updates(s.cfg.ai == AiMode::Paused || s.leap.airborne());
    let still = s.cfg.ai == AiMode::Still;
    f.set_disabled_movement(still);
    f.set_disabled_secondary_actions(still);
    f.set_disabled_hit(s.cfg.invulnerable);
    if s.cfg.size != 100 {
        let k = s.cfg.size as f32 / 100.0;
        let ctrl = &mut chr.chr_ctrl;
        ctrl.scale_size_x = s.orig_scale[0] * k;
        ctrl.scale_size_y = s.orig_scale[1] * k;
        ctrl.scale_size_z = s.orig_scale[2] * k;
    }
    chr.team_type = match s.cfg.team {
        Team::AsSpawned => s.origin_team,
        Team::Ally => TEAM_PLAYER_SIDE,
        Team::Neutral => s.cfg.neutral_team,
        Team::Raw(v) => v,
    };
}

/// What the talk menu shows of one spawned character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnedRow {
    pub id: u32,
    pub template: Template,
    /// Its model's display mask (bit n = part n shown), when found.
    pub mask: Option<u32>,
    /// Pieces of its equipment left out (bit n = EQUIP_SLOTS[n]).
    pub equip_off: u16,
    pub hp: i32,
    pub max_hp: i32,
    pub dead: bool,
    pub ai: AiMode,
    pub team: Team,
    pub group: u8,
}

/// Actions on one spawned character (talk menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneAct {
    Bring,
    Heal,
    NextAi,
    NextTeam,
    NextGroup,
    Remove,
    /// Shows or hides one part of its model.
    TogglePart(u8),
    /// Takes one piece of its equipment off, or puts it back (EQUIP_SLOTS).
    ToggleEquip(u8),
    /// A row that only informs (where the game has it, its health): nothing.
    Info,
}

/// The pieces of a human's CharaInitParam the equipment page can leave out.
pub const EQUIP_SLOTS: [&str; 11] = [
    "Right hand weapon",
    "Right hand, second weapon",
    "Left hand weapon",
    "Left hand, second weapon",
    "Head",
    "Body",
    "Arms",
    "Legs",
    "Face and hair",
    "Talismans",
    "Spells",
];

/// Talismans a spawned human is created without: Millicent's (4020, her
/// prosthesis; also two other looks of the game have it) cost about 20 fps
/// while she lived (60 -> 40, measured). Map characters keep theirs: the
/// CharaInitParam row leaves it out only while the spawn is created.
const HEAVY_TALISMANS: [i32; 1] = [4020];

/// CharaInitParam fields, each with the slot of EQUIP_SLOTS it belongs to.
const EQUIP_FIELDS: usize = 20;
fn equip_field_slot(f: usize) -> usize {
    match f {
        0..=8 => f,
        9..=12 => 9,
        _ => 10,
    }
}

fn equip_get(r: &eldenring::param::CHARACTER_INIT_PARAM, f: usize) -> i32 {
    match f {
        0 => r.equip_wep_right(),
        1 => r.equip_subwep_right(),
        2 => r.equip_wep_left(),
        3 => r.equip_subwep_left(),
        4 => r.equip_helm(),
        5 => r.equip_armer(),
        6 => r.equip_gaunt(),
        7 => r.equip_leg(),
        8 => r.npc_player_face_gen_id(),
        9 => r.equip_accessory01(),
        10 => r.equip_accessory02(),
        11 => r.equip_accessory03(),
        12 => r.equip_accessory04(),
        13 => r.equip_spell_01(),
        14 => r.equip_spell_02(),
        15 => r.equip_spell_03(),
        16 => r.equip_spell_04(),
        17 => r.equip_spell_05(),
        18 => r.equip_spell_06(),
        _ => r.equip_spell_07(),
    }
}

fn equip_set(r: &mut eldenring::param::CHARACTER_INIT_PARAM, f: usize, v: i32) {
    match f {
        0 => r.set_equip_wep_right(v),
        1 => r.set_equip_subwep_right(v),
        2 => r.set_equip_wep_left(v),
        3 => r.set_equip_subwep_left(v),
        4 => r.set_equip_helm(v),
        5 => r.set_equip_armer(v),
        6 => r.set_equip_gaunt(v),
        7 => r.set_equip_leg(v),
        8 => r.set_npc_player_face_gen_id(v),
        9 => r.set_equip_accessory01(v),
        10 => r.set_equip_accessory02(v),
        11 => r.set_equip_accessory03(v),
        12 => r.set_equip_accessory04(v),
        13 => r.set_equip_spell_01(v),
        14 => r.set_equip_spell_02(v),
        15 => r.set_equip_spell_03(v),
        16 => r.set_equip_spell_04(v),
        17 => r.set_equip_spell_05(v),
        18 => r.set_equip_spell_06(v),
        _ => r.set_equip_spell_07(v),
    }
}

/// Where a character keeps the parts of its model it shows (bit n = part n;
/// NpcParam modelDispMask at creation), WW 2.7.2.0, found by comparing two
/// Malenia rows in memory (0x00203401 / 0x00100000): ChrIns+0x3C8, and +0x138
/// of its CSChrModelIns (what is drawn).
const CHR_MASK: usize = 0x3C8;
const MODEL_INS_MASK: usize = 0x138;

fn model_ins_of(chr: &ChrIns) -> Option<usize> {
    let at = chr as *const ChrIns as usize + std::mem::offset_of!(ChrIns, chr_model_ins);
    game::read_usize(at).filter(|p| *p > 0x10000 && *p % 8 == 0 && game::readable(*p + MODEL_INS_MASK, 4))
}

/// The display mask, when both places hold the same one (so they are what
/// was found in 2.7.2.0).
fn model_mask(chr: &ChrIns) -> Option<u32> {
    let base = chr as *const ChrIns as usize;
    let a = unsafe { *((base + CHR_MASK) as *const u32) };
    let b = unsafe { *((model_ins_of(chr)? + MODEL_INS_MASK) as *const u32) };
    (a == b).then_some(a)
}

/// The other places that hold the parts the model shows, found by comparing
/// Malenia alive and dead (2.7.2.0): [CSChrModelIns+0x18]+0x160 and
/// [CSChrModelIns+0x130]+0x18.
const MODEL_PART_PLACES: [(usize, usize); 2] = [(0x18, 0x160), (0x130, 0x18)];

/// Puts `mask` back in every place that holds the model's parts, when they
/// differ from it. Each place must hold a mask of this model (only bits the
/// alive mask or the current one have), else nothing is written. True when
/// something was written (the log line is only for the first time).
fn restore_parts(chr: &mut ChrIns, mask: u32) -> bool {
    let Some(ins) = model_ins_of(chr) else { return false };
    let base = chr as *mut ChrIns as usize;
    let current = unsafe { *((base + CHR_MASK) as *const u32) };
    if current == mask {
        return false;
    }
    let mut places = vec![base + CHR_MASK, ins + MODEL_INS_MASK];
    for (ptr, off) in MODEL_PART_PLACES {
        if let Some(p) = game::read_usize(ins + ptr).filter(|p| *p > 0x10000 && *p % 8 == 0 && game::readable(*p + off, 4)) {
            places.push(p + off);
        }
    }
    let mut wrote = false;
    for a in places {
        let v = unsafe { *(a as *const u32) };
        if v == current || v == mask {
            unsafe { *(a as *mut u32) = mask };
            wrote = true;
        }
    }
    wrote
}

/// Sets a NpcParam row's model parts (modelDispMask0-31 from bit n).
fn set_row_mask(r: &mut eldenring::param::NPC_PARAM_ST, mask: u32) {
    r.set_model_disp_mask0(mask & (1 << 0) != 0);
    r.set_model_disp_mask1(mask & (1 << 1) != 0);
    r.set_model_disp_mask2(mask & (1 << 2) != 0);
    r.set_model_disp_mask3(mask & (1 << 3) != 0);
    r.set_model_disp_mask4(mask & (1 << 4) != 0);
    r.set_model_disp_mask5(mask & (1 << 5) != 0);
    r.set_model_disp_mask6(mask & (1 << 6) != 0);
    r.set_model_disp_mask7(mask & (1 << 7) != 0);
    r.set_model_disp_mask8(mask & (1 << 8) != 0);
    r.set_model_disp_mask9(mask & (1 << 9) != 0);
    r.set_model_disp_mask10(mask & (1 << 10) != 0);
    r.set_model_disp_mask11(mask & (1 << 11) != 0);
    r.set_model_disp_mask12(mask & (1 << 12) != 0);
    r.set_model_disp_mask13(mask & (1 << 13) != 0);
    r.set_model_disp_mask14(mask & (1 << 14) != 0);
    r.set_model_disp_mask15(mask & (1 << 15) != 0);
    r.set_model_disp_mask16(mask & (1 << 16) != 0);
    r.set_model_disp_mask17(mask & (1 << 17) != 0);
    r.set_model_disp_mask18(mask & (1 << 18) != 0);
    r.set_model_disp_mask19(mask & (1 << 19) != 0);
    r.set_model_disp_mask20(mask & (1 << 20) != 0);
    r.set_model_disp_mask21(mask & (1 << 21) != 0);
    r.set_model_disp_mask22(mask & (1 << 22) != 0);
    r.set_model_disp_mask23(mask & (1 << 23) != 0);
    r.set_model_disp_mask24(mask & (1 << 24) != 0);
    r.set_model_disp_mask25(mask & (1 << 25) != 0);
    r.set_model_disp_mask26(mask & (1 << 26) != 0);
    r.set_model_disp_mask27(mask & (1 << 27) != 0);
    r.set_model_disp_mask28(mask & (1 << 28) != 0);
    r.set_model_disp_mask29(mask & (1 << 29) != 0);
    r.set_model_disp_mask30(mask & (1 << 30) != 0);
    r.set_model_disp_mask31(mask & (1 << 31) != 0);
}


/// Moves a character and, where its home point is (ChrIns+0x80 holds a
/// point near it), its home point too, so its AI does not walk back.
/// Returns whether the home point moved, and what was there.
fn move_with_home(chr: &mut ChrIns, pos: [f32; 3], yaw: f32) -> (bool, Option<[f32; 3]>) {
    let from = pos_of(chr);
    teleport(chr, pos);
    set_yaw(chr, yaw);
    // Only where the home point is expected: in another game version +0x80
    // may be something else. The game shifts it with every other position as
    // the player moves through the map (seen in game: whole metres), so the
    // check is against where the character stands, not a stored point.
    let home = chr as *mut ChrIns as usize + HOME_OFFSET;
    let held = game::read_vec(home);
    let holds_home = held.is_some_and(|v| {
        v.iter().all(|x| x.is_finite())
            && ((v[0] - from[0]).powi(2) + (v[2] - from[2]).powi(2)).sqrt() < 60.0
            && (v[1] - from[1]).abs() < 30.0
    });
    if holds_home {
        unsafe {
            let p = home as *mut f32;
            p.write(pos[0]);
            p.add(1).write(pos[1]);
            p.add(2).write(pos[2]);
        }
    }
    (holds_home, held)
}

/// Sets a character's home point (the point its AI walks back to without a
/// target) in both places that hold it, where they look like one (within 60
/// m of the character). Returns how many places were written.
fn set_home(chr: &mut ChrIns, pos: [f32; 3]) -> u32 {
    let at = pos_of(chr);
    let looks_like_home = |v: Option<[f32; 3]>| {
        v.is_some_and(|v| {
            v.iter().all(|x| x.is_finite())
                && ((v[0] - at[0]).powi(2) + (v[2] - at[2]).powi(2)).sqrt() < 60.0
                && (v[1] - at[1]).abs() < 30.0
        })
    };
    let base = chr as *mut ChrIns as usize;
    // ChrIns::initial_position (where it was created) only. The other place
    // the 1.0.0-beta probe found in one EnemyIns ([ChrIns+0x470]+0xB0) is
    // something else in other characters: written every half second, it hung
    // the game with Malenia (and with humans, where +0x470 is another object).
    let places = [base + std::mem::offset_of!(ChrIns, initial_position)];
    let mut n = 0;
    for a in places {
        if looks_like_home(game::read_vec(a)) {
            unsafe {
                let p = a as *mut f32;
                p.write_unaligned(pos[0]);
                p.add(1).write_unaligned(pos[1]);
                p.add(2).write_unaligned(pos[2]);
            }
            n += 1;
        }
    }
    n
}

/// Removes the SpEffects of its NpcParam row (all 32 slots; used on dead
/// characters only: Millicent's death mist comes from one of slots 0-15).
/// Returns what it removed.
fn remove_row_speffects(chr: &mut ChrIns, npc_param_id: i32) -> Vec<i32> {
    use eldenring::cs::{NpcParam, SoloParamRepository};
    use fromsoftware_shared::FromStatic;
    let Ok(repo) = (unsafe { SoloParamRepository::instance() }) else { return Vec::new() };
    let Some(r) = repo.get::<NpcParam>(npc_param_id.max(0) as u32) else { return Vec::new() };
    let ids = [
        r.sp_effect_id0(),
        r.sp_effect_id1(),
        r.sp_effect_id2(),
        r.sp_effect_id3(),
        r.sp_effect_id4(),
        r.sp_effect_id5(),
        r.sp_effect_id6(),
        r.sp_effect_id7(),
        r.sp_effect_id8(),
        r.sp_effect_id9(),
        r.sp_effect_id10(),
        r.sp_effect_id11(),
        r.sp_effect_id12(),
        r.sp_effect_id13(),
        r.sp_effect_id14(),
        r.sp_effect_id15(),
        r.sp_effect_id16(),
        r.sp_effect_id17(),
        r.sp_effect_id18(),
        r.sp_effect_id19(),
        r.sp_effect_id20(),
        r.sp_effect_id21(),
        r.sp_effect_id22(),
        r.sp_effect_id23(),
        r.sp_effect_id24(),
        r.sp_effect_id25(),
        r.sp_effect_id26(),
        r.sp_effect_id27(),
        r.sp_effect_id28(),
        r.sp_effect_id29(),
        r.sp_effect_id30(),
        r.sp_effect_id31(),
    ];
    let ids: Vec<i32> = ids.into_iter().filter(|i| *i > 0).collect();
    for id in &ids {
        chr.remove_speffect(*id);
    }
    ids
}

/// BuddyAi applies to it: on the ally side, or an ally row (co-op summon)
/// on its own side.
fn companion_side(cfg: &Config, npc_param_id: i32) -> bool {
    cfg.team == Team::Ally
        || (cfg.team == Team::AsSpawned && npc_param_id > 0 && crate::catalog::is_ally_row(npc_param_id as u32))
}

fn hide(chr: &mut ChrIns) {
    chr.debug_flags.set_character_disabled(true);
    chr.debug_flags.set_force_unloaded(true);
}
