//! What the map events of a few bosses do that a spawned copy, away from its
//! map, would miss (read from the game's EMEVD and AI scripts, 1.17.x).
//!
//! - Starscourge Radahn (c4730): his AI's meteor leap (phase 2) jumps into
//!   the sky; the leap gives him SpEffect 13906 and the event of his map
//!   (m60_52_38_00, 1252382820) hides him, waits 5 s, moves him onto the
//!   player and plays 3037 (the fall). Without it he stayed up there: gone.
//! - Promised Consort Radahn (c5220): the same leap, SpEffect 20011572; his
//!   event (m20_01_00_00, 20012835) moves him onto the player and plays 3024.
//! - Tibia Mariner (c4950, c5620): his AI only waits between teleports
//!   (3021, sinking) when it has one of SpEffects 15346-15349, which his map
//!   placement gives him (MSB SpEffectSetParam 49500010-49500040). Without
//!   one the AI picked the teleport every time it planned.

use std::time::{Duration, Instant};

/// A leap out of sight that the map's event finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leap {
    /// The SpEffect the leap gives the character.
    pub trigger: i32,
    /// How long the event keeps it hidden before it comes down.
    pub delay: Duration,
    /// The animation it comes down with.
    pub land_anim: i32,
    /// A SpEffect the event gives it when it comes back (0 = none).
    pub land_speffect: i32,
}

/// SpEffects a map placement gives the character: when it has none of
/// `any_of`, it gets `default`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marker {
    pub any_of: &'static [i32],
    pub default: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BossFix {
    pub leap: Option<Leap>,
    pub marker: Option<Marker>,
}

/// SpEffect 13918 (3 s): what Radahn's event gives him (he sees far, to find
/// his target again).
const RADAHN_LEAP: Leap = Leap {
    trigger: 13906,
    delay: Duration::from_secs(5),
    land_anim: 3037,
    land_speffect: 13918,
};

/// The event waits for two short animations of a helper character first
/// (about a second and a half), then 0.4 s.
const CONSORT_LEAP: Leap = Leap {
    trigger: 20011572,
    delay: Duration::from_millis(2000),
    land_anim: 3024,
    land_speffect: 0,
};

/// 15346: teleport every 120 s (Weeping Peninsula); 15347 and 15348: every
/// 45-65 s (Limgrave, Liurnia); 15349: never (Altus). The open-world one.
const TIBIA_MARKER: Marker = Marker {
    any_of: &[15346, 15347, 15348, 15349],
    default: 15347,
};

/// The fixes a character of model `chr_id` (cXXXX number) needs.
pub fn for_model(chr_id: i32) -> BossFix {
    match chr_id {
        4730 => BossFix { leap: Some(RADAHN_LEAP), marker: None },
        5220 => BossFix { leap: Some(CONSORT_LEAP), marker: None },
        4950 | 5620 => BossFix { leap: None, marker: Some(TIBIA_MARKER) },
        _ => BossFix::default(),
    }
}

/// What to do this frame with a leaping character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeapStep {
    Nothing,
    /// The leap started: hide it.
    Started,
    /// Time to come down.
    Land,
}

/// One leap at a time. After it lands, the trigger must be gone once before
/// another leap counts (the SpEffect may outlast the hidden time: frozen, its
/// timer does not run).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeapState {
    since: Option<Instant>,
    armed: bool,
}

impl Default for LeapState {
    fn default() -> Self {
        LeapState { since: None, armed: true }
    }
}

impl LeapState {
    /// Out of sight, waiting to come down.
    pub fn airborne(&self) -> bool {
        self.since.is_some()
    }

    pub fn step(&mut self, has_trigger: bool, now: Instant, delay: Duration) -> LeapStep {
        if let Some(t) = self.since {
            if now.saturating_duration_since(t) >= delay {
                self.since = None;
                self.armed = false;
                return LeapStep::Land;
            }
            return LeapStep::Nothing;
        }
        if !has_trigger {
            self.armed = true;
            return LeapStep::Nothing;
        }
        if self.armed {
            self.since = Some(now);
            self.armed = false;
            return LeapStep::Started;
        }
        LeapStep::Nothing
    }
}

/// Whether the character comes down on the player (as the map's event does)
/// or where it jumped from: only when it fights the player.
pub fn lands_on_player(team: crate::config::Team) -> bool {
    use crate::config::Team;
    matches!(team, Team::AsSpawned | Team::Raw(6 | 23 | 24 | 29))
}

/// The marker a character with SpEffects `has` needs, if any.
pub fn missing_marker(m: &Marker, has: impl Fn(i32) -> bool) -> Option<i32> {
    (!m.any_of.iter().any(|id| has(*id))).then_some(m.default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Team;

    #[test]
    fn only_the_known_bosses_get_fixes() {
        assert_eq!(for_model(4730).leap, Some(RADAHN_LEAP));
        assert_eq!(for_model(5220).leap, Some(CONSORT_LEAP));
        assert_eq!(for_model(4950).marker, Some(TIBIA_MARKER));
        assert_eq!(for_model(5620).marker, Some(TIBIA_MARKER));
        assert_eq!(for_model(2120), BossFix::default());
        assert_eq!(for_model(0), BossFix::default());
    }

    #[test]
    fn a_leap_lands_after_the_delay_once() {
        let d = Duration::from_secs(5);
        let t0 = Instant::now();
        let mut s = LeapState::default();
        assert_eq!(s.step(false, t0, d), LeapStep::Nothing);
        assert_eq!(s.step(true, t0, d), LeapStep::Started);
        assert!(s.airborne());
        assert_eq!(s.step(true, t0 + Duration::from_secs(1), d), LeapStep::Nothing);
        assert_eq!(s.step(false, t0 + Duration::from_secs(4), d), LeapStep::Nothing);
        assert_eq!(s.step(false, t0 + d, d), LeapStep::Land);
        assert!(!s.airborne());
        // Landed: nothing more until the next leap.
        assert_eq!(s.step(false, t0 + Duration::from_secs(6), d), LeapStep::Nothing);
    }

    #[test]
    fn a_trigger_left_over_from_the_last_leap_does_not_start_another() {
        let d = Duration::from_secs(5);
        let t0 = Instant::now();
        let mut s = LeapState::default();
        assert_eq!(s.step(true, t0, d), LeapStep::Started);
        assert_eq!(s.step(true, t0 + d, d), LeapStep::Land);
        // Still has it (its timer was frozen): not a new leap.
        assert_eq!(s.step(true, t0 + d, d), LeapStep::Nothing);
        assert_eq!(s.step(true, t0 + d * 2, d), LeapStep::Nothing);
        // Gone, then back: the next leap.
        assert_eq!(s.step(false, t0 + d * 2, d), LeapStep::Nothing);
        assert_eq!(s.step(true, t0 + d * 3, d), LeapStep::Started);
    }

    #[test]
    fn it_lands_on_the_player_only_when_it_fights_the_player() {
        assert!(lands_on_player(Team::AsSpawned));
        assert!(lands_on_player(Team::Raw(6)));
        assert!(lands_on_player(Team::Raw(29)));
        assert!(!lands_on_player(Team::Ally));
        assert!(!lands_on_player(Team::Neutral));
        assert!(!lands_on_player(Team::Raw(47)));
    }

    #[test]
    fn the_tibia_marker_is_given_only_when_none_is_there() {
        assert_eq!(missing_marker(&TIBIA_MARKER, |_| false), Some(15347));
        assert_eq!(missing_marker(&TIBIA_MARKER, |id| id == 15346), None);
        assert_eq!(missing_marker(&TIBIA_MARKER, |id| id == 15349), None);
        assert_eq!(missing_marker(&TIBIA_MARKER, |id| id == 15330), Some(15347));
    }
}
