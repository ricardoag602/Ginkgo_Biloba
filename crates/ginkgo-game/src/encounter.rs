//! Contact-triggered attacks resolve once at the end of each windup.

use std::num::{NonZeroU32, NonZeroU64};
use std::time::Duration;

use engine_2d::{Aabb, Affine2};
use engine_rhythm::TimingGrade;
use engine_scene::{BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, Scene, SceneError, SceneObject};
use serde::Deserialize;

use crate::melee::{self, SlashFeedback};

pub const CYPRESS_COMPONENT: &str = "ginkgo.cypress";
pub(crate) const HEALTH_COMPONENT: &str = "ginkgo.health";
const IMPACT_FLASH: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    pub current: u32,
    pub max: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackCue {
    Windup,
    Impact,
    Interrupted,
}

#[derive(Deserialize)]
struct HealthConfig {
    max: NonZeroU32,
}

#[derive(Deserialize)]
struct CypressConfig {
    attack_hitbox: String,
    windup_ms: u64,
    recovery_ms: NonZeroU64,
    damage: NonZeroU32,
    max_health: Option<NonZeroU32>,
}

struct Collider {
    object_index: usize,
    size: [f32; 2],
    bounds: Option<Aabb>,
    pose: Option<Affine2>,
}

struct Player {
    collider: Collider,
    health: Health,
}

enum Phase {
    Ready,
    Windup(Duration),
    Recovery {
        remaining: Duration,
        interrupted: bool,
    },
}

struct EnemyBody {
    collider: Collider,
    health: Health,
}

struct Attack {
    collider: Collider,
    body: Option<EnemyBody>,
    windup: Duration,
    recovery: Duration,
    damage: u32,
    phase: Phase,
}

pub struct Encounter {
    player: Option<Player>,
    attacks: Vec<Attack>,
}

impl Encounter {
    pub(crate) fn load(scene: &Scene, player_index: Option<usize>) -> Result<Self, SceneError> {
        let mut player = None;
        if let Some(index) = player_index {
            let object = &scene.objects[index];
            if let Some(config) = object.component::<HealthConfig>(HEALTH_COMPONENT)? {
                let max = config.max.get();
                player = Some(Player {
                    collider: Collider::load(object, index)?,
                    health: Health { current: max, max },
                });
            }
        }

        let mut attacks = Vec::new();
        for (body_index, object) in scene.objects.iter().enumerate() {
            if !object
                .components
                .get(CYPRESS_COMPONENT)
                .is_some_and(|settings| settings.get("attack_hitbox").is_some())
            {
                continue;
            }
            let config = object
                .component::<CypressConfig>(CYPRESS_COMPONENT)?
                .unwrap();
            let Some(index) = scene
                .objects
                .iter()
                .position(|target| target.id == config.attack_hitbox)
            else {
                return Err(SceneError::Invalid(format!(
                    "cypress {} references missing attack hitbox {}",
                    object.id, config.attack_hitbox
                )));
            };
            attacks.push(Attack {
                collider: Collider::load(&scene.objects[index], index)?,
                body: config
                    .max_health
                    .map(|max| {
                        let max = max.get();
                        Ok::<_, SceneError>(EnemyBody {
                            collider: Collider::load(object, body_index)?,
                            health: Health { current: max, max },
                        })
                    })
                    .transpose()?,
                windup: Duration::from_millis(config.windup_ms),
                recovery: Duration::from_millis(config.recovery_ms.get()),
                damage: config.damage.get(),
                phase: Phase::Ready,
            });
        }
        Ok(Self { player, attacks })
    }

    pub fn health(&self) -> Option<Health> {
        self.player.as_ref().map(|player| player.health)
    }

    pub(crate) fn restore_health(&mut self, health: Health) {
        if let Some(player) = &mut self.player {
            player.health.current = health.current.min(player.health.max);
        }
    }

    pub fn cues(&self) -> impl Iterator<Item = (Aabb, AttackCue)> + '_ {
        self.attacks
            .iter()
            .filter_map(|attack| Some((attack.collider.bounds?, attack.cue()?)))
    }

    pub fn enemies(&self) -> impl Iterator<Item = (Aabb, Health)> + '_ {
        self.attacks.iter().filter_map(|attack| {
            let body = attack.body.as_ref()?;
            Some((body.collider.bounds?, body.health))
        })
    }

    pub(crate) fn target_at(&self, aim: [f64; 2], poses: &[Affine2]) -> Option<(usize, [f64; 2])> {
        let point = aim.map(|value| value as f32);
        self.attacks
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, attack)| {
                let body = attack
                    .body
                    .as_ref()
                    .filter(|body| body.health.current > 0)?;
                let pose = poses[body.collider.object_index];
                let bounds = Aabb::from_local_box(body.collider.size, pose)?;
                bounds
                    .intersects_segment(point, point)
                    .then(|| (index, pose.transform_point([0.0; 2])))
            })
    }

    pub(crate) fn slash(
        &mut self,
        poses: &[Affine2],
        origin: [f64; 2],
        facing: [f64; 2],
        orbit_target: Option<usize>,
        grade: Option<TimingGrade>,
    ) -> SlashFeedback {
        let mut feedback = SlashFeedback {
            grade,
            hits: 0,
            damage: 0,
            interrupted: false,
        };
        for (index, attack) in self.attacks.iter_mut().enumerate() {
            let Some(body) = attack.body.as_mut().filter(|body| body.health.current > 0) else {
                continue;
            };
            body.collider.refresh(poses);
            let hit = orbit_target.map_or_else(
                || {
                    body.collider
                        .bounds
                        .is_some_and(|bounds| melee::front_hits(bounds, origin, facing))
                },
                |target| index == target,
            );
            if !hit {
                continue;
            }
            let damage = if orbit_target.is_some() { 35 } else { 25 };
            let dealt = damage.min(body.health.current);
            body.health.current -= dealt;
            feedback.hits += 1;
            feedback.damage += dealt;
            if matches!(grade, Some(TimingGrade::Perfect | TimingGrade::OnBeat))
                && matches!(attack.phase, Phase::Windup(_))
            {
                attack.phase = Phase::Recovery {
                    remaining: attack.recovery,
                    interrupted: true,
                };
                feedback.interrupted = true;
            } else if body.health.current == 0 {
                attack.phase = Phase::Ready;
            }
        }
        feedback
    }

    pub(crate) fn advance(
        &mut self,
        elapsed: Duration,
        poses: &[Affine2],
        song_position: Option<Duration>,
    ) -> bool {
        let Some(player) = self.player.as_mut().filter(|_| !self.attacks.is_empty()) else {
            return false;
        };
        player.collider.refresh(poses);
        let mut changed = false;
        for attack in &mut self.attacks {
            if let Some(body) = &mut attack.body {
                body.collider.refresh(poses);
            }
            attack.collider.refresh(poses);
            let before = attack.cue();
            let overlaps = player
                .collider
                .bounds
                .zip(attack.collider.bounds)
                .is_some_and(|(player, attack)| player.overlaps(attack));
            match attack.phase {
                Phase::Ready
                    if overlaps
                        && player.health.current > 0
                        && attack
                            .body
                            .as_ref()
                            .is_none_or(|body| body.health.current > 0)
                        && melee::windup_fits_next_beat(attack.windup, song_position) =>
                {
                    attack.phase = Phase::Windup(attack.windup);
                }
                Phase::Ready => {}
                Phase::Windup(left) if elapsed >= left => {
                    if overlaps && player.health.current > 0 {
                        player.health.current = player.health.current.saturating_sub(attack.damage);
                        changed = true;
                    }
                    attack.phase = Phase::Recovery {
                        remaining: attack.recovery,
                        interrupted: false,
                    };
                }
                Phase::Windup(left) => attack.phase = Phase::Windup(left - elapsed),
                Phase::Recovery { remaining, .. } if elapsed >= remaining => {
                    attack.phase = Phase::Ready
                }
                Phase::Recovery {
                    remaining,
                    interrupted,
                } => {
                    attack.phase = Phase::Recovery {
                        remaining: remaining - elapsed,
                        interrupted,
                    }
                }
            }
            changed |= before != attack.cue();
        }
        changed
    }
}

impl Attack {
    fn cue(&self) -> Option<AttackCue> {
        match self.phase {
            Phase::Windup(_) => Some(AttackCue::Windup),
            Phase::Recovery {
                remaining,
                interrupted,
            } if self.recovery - remaining < IMPACT_FLASH => Some(if interrupted {
                AttackCue::Interrupted
            } else {
                AttackCue::Impact
            }),
            _ => None,
        }
    }
}

impl Collider {
    fn load(object: &SceneObject, object_index: usize) -> Result<Self, SceneError> {
        let collider = object
            .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)?
            .ok_or_else(|| {
                SceneError::Invalid(format!("{} needs an engine.box_collider_2d", object.id))
            })?;
        Ok(Self {
            object_index,
            size: collider.size,
            bounds: None,
            pose: None,
        })
    }

    fn refresh(&mut self, poses: &[Affine2]) {
        let pose = poses[self.object_index];
        if self.pose != Some(pose) {
            self.bounds = Aabb::from_local_box(self.size, pose);
            self.pose = Some(pose);
        }
    }
}
