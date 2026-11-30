use crate::Aabb;

struct Contact {
    time: f64,
    axes: [bool; 2],
}

impl Aabb {
    /// Sweeps a box through stationary obstacles and slides along the first face it hits.
    /// An existing overlap is ignored so the mover can leave it.
    pub fn move_and_slide(
        self,
        delta: [f64; 2],
        solids: impl Iterator<Item = Aabb> + Clone,
    ) -> [f64; 2] {
        if !delta.into_iter().all(f64::is_finite) {
            return [0.0; 2];
        }
        let mut position = [0.0; 2];
        let mut remaining = delta;
        // Each contact removes at least one axis of the remaining motion.
        for _ in 0..2 {
            if remaining == [0.0; 2] {
                break;
            }
            let mut earliest: Option<Contact> = None;
            for solid in solids.clone() {
                let Some(hit) = sweep(self, position, remaining, solid) else {
                    continue;
                };
                match earliest.as_mut() {
                    Some(current) if hit.time == current.time => {
                        for (axis, blocked) in current.axes.iter_mut().zip(hit.axes) {
                            *axis |= blocked;
                        }
                    }
                    Some(current) if hit.time > current.time => {}
                    _ => earliest = Some(hit),
                }
            }
            let Some(hit) = earliest else {
                for (position, step) in position.iter_mut().zip(remaining) {
                    *position += step;
                }
                break;
            };
            for axis in 0..2 {
                let step = remaining[axis] * hit.time;
                if hit.axes[axis] {
                    // Keep a small gap that survives rounding back into the scene's f32 positions.
                    let contact = position[axis] + step;
                    let coordinate = (f64::from(self.min[axis]) + contact)
                        .abs()
                        .max((f64::from(self.max[axis]) + contact).abs());
                    let gap = (coordinate * f64::from(f32::EPSILON) * 4.0).max(1e-6);
                    position[axis] += step.signum() * (step.abs() - gap).max(0.0);
                    remaining[axis] = 0.0;
                } else {
                    position[axis] += step;
                    remaining[axis] *= 1.0 - hit.time;
                }
            }
        }
        position
    }
}

fn sweep(body: Aabb, position: [f64; 2], delta: [f64; 2], solid: Aabb) -> Option<Contact> {
    let mut entry = [f64::NEG_INFINITY; 2];
    let mut exit = f64::INFINITY;
    for (axis, entry) in entry.iter_mut().enumerate() {
        let low = f64::from(body.min[axis]) + position[axis];
        let high = f64::from(body.max[axis]) + position[axis];
        let wall_low = f64::from(solid.min[axis]);
        let wall_high = f64::from(solid.max[axis]);
        if delta[axis] == 0.0 {
            if low >= wall_high || high <= wall_low {
                return None;
            }
            continue;
        }
        let a = (wall_low - high) / delta[axis];
        let b = (wall_high - low) / delta[axis];
        *entry = a.min(b);
        exit = exit.min(a.max(b));
    }
    let time = entry[0].max(entry[1]);
    ((0.0..=1.0).contains(&time) && time < exit).then(|| Contact {
        time,
        axes: entry.map(|axis| axis == time),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_diagonal_move_stops_at_a_thin_wall_and_keeps_sliding() {
        let body = Aabb::new([0.0, 0.0], [1.0, 1.0]).unwrap();
        let wall = Aabb::new([2.0, -10.0], [2.1, 10.0]).unwrap();
        let [x, y] = body.move_and_slide([30.0, 3.0], [wall].into_iter());
        assert!((0.999..1.0).contains(&x));
        assert!((y - 3.0).abs() < 1e-9);

        let touching = Aabb::new([1.0, 0.0], [2.0, 1.0]).unwrap();
        assert_eq!(
            touching.move_and_slide([0.0, 3.0], [wall].into_iter()),
            [0.0, 3.0]
        );
        assert_eq!(
            touching.move_and_slide([-3.0, 0.0], [wall].into_iter()),
            [-3.0, 0.0]
        );
    }

    #[test]
    fn a_corner_blocks_both_axes_and_an_overlapping_spawn_can_leave() {
        let body = Aabb::new([0.0, 0.0], [1.0, 1.0]).unwrap();
        let corner = Aabb::new([2.0, 2.0], [3.0, 3.0]).unwrap();
        let [x, y] = body.move_and_slide([8.0, 8.0], [corner].into_iter());
        assert!((0.999..1.0).contains(&x));
        assert_eq!(x, y);

        let overlap = Aabb::new([0.5, 0.5], [2.0, 2.0]).unwrap();
        assert_eq!(
            body.move_and_slide([-3.0, 0.0], [overlap].into_iter()),
            [-3.0, 0.0]
        );
    }
}
