use std::ops::Range;

use engine_2d::Affine2;

use crate::{Scene, SceneError, SceneObject};

/// World poses for a scene whose object order and parent links stay fixed during Play.
pub struct WorldTransforms {
    poses: Vec<Affine2>,
    parents: Vec<Option<usize>>,
    preorder: Vec<usize>,
    subtrees: Vec<Range<usize>>,
    roots_to_update: Vec<usize>,
}

impl WorldTransforms {
    pub fn new(scene: &Scene) -> Result<Self, SceneError> {
        let hierarchy = scene.hierarchy()?;
        let mut poses = vec![Affine2::IDENTITY; scene.objects.len()];
        for index in hierarchy.parent_first {
            poses[index] = resolve(
                &scene.objects[index],
                hierarchy.parents[index].map(|parent| poses[parent]),
            )?;
        }

        // Give each object a contiguous range containing itself and all its descendants.
        let mut children = vec![Vec::new(); poses.len()];
        let mut roots = Vec::new();
        for (index, &parent) in hierarchy.parents.iter().enumerate() {
            match parent {
                Some(parent) => children[parent].push(index),
                None => roots.push(index),
            }
        }
        let mut preorder = Vec::with_capacity(poses.len());
        let mut subtrees = vec![0..0; poses.len()];
        let mut stack: Vec<_> = roots
            .into_iter()
            .rev()
            .map(|index| (index, false))
            .collect();
        while let Some((index, exit)) = stack.pop() {
            if exit {
                subtrees[index].end = preorder.len();
            } else {
                subtrees[index].start = preorder.len();
                preorder.push(index);
                stack.push((index, true));
                stack.extend(children[index].iter().rev().map(|&child| (child, false)));
            }
        }
        Ok(Self {
            poses,
            parents: hierarchy.parents,
            preorder,
            subtrees,
            roots_to_update: Vec::new(),
        })
    }

    pub fn poses(&self) -> &[Affine2] {
        &self.poses
    }

    pub fn parent_pose(&self, index: usize) -> Affine2 {
        self.parents[index].map_or(Affine2::IDENTITY, |parent| self.poses[parent])
    }

    /// Whether the object is the subtree root or one of its descendants.
    pub fn is_in_subtree(&self, subtree: usize, object: usize) -> bool {
        self.subtrees[subtree].contains(&self.subtrees[object].start)
    }

    /// Refreshes moved objects and their descendants in parent-first order.
    /// `scene` must have the same object order and parent links used to build this cache.
    pub fn refresh(
        &mut self,
        scene: &Scene,
        moved: &[usize],
        mut updated: impl FnMut(usize),
    ) -> Result<usize, SceneError> {
        if scene.objects.len() != self.poses.len() {
            return Err(SceneError::Invalid(
                "scene object count changed during Play".into(),
            ));
        }
        self.roots_to_update.clear();
        for &index in moved {
            let subtree = self.subtrees.get(index).ok_or_else(|| {
                SceneError::Invalid(format!("invalid moved object index {index}"))
            })?;
            self.roots_to_update.push(subtree.start);
        }
        self.roots_to_update.sort_unstable();

        let mut covered_until = 0;
        let mut count = 0;
        for &start in &self.roots_to_update {
            if start < covered_until {
                continue;
            }
            let root = self.preorder[start];
            covered_until = self.subtrees[root].end;
            for &index in &self.preorder[start..covered_until] {
                self.poses[index] = resolve(
                    &scene.objects[index],
                    self.parents[index].map(|parent| self.poses[parent]),
                )?;
                updated(index);
            }
            count += covered_until - start;
        }
        Ok(count)
    }
}

pub(crate) fn resolve(
    object: &SceneObject,
    parent: Option<Affine2>,
) -> Result<Affine2, SceneError> {
    let local = Affine2::from_trs(
        object.transform.position.map(f64::from),
        f64::from(object.transform.rotation_degrees).to_radians(),
        object.transform.scale.map(f64::from),
    );
    let pose = parent.map_or(local, |parent| parent.compose(local));
    if !pose.is_finite() {
        return Err(SceneError::Invalid(format!(
            "object {} has a non-finite world transform",
            object.id
        )));
    }
    Ok(pose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_parent_and_child_refreshes_their_subtree_once() {
        let mut scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        scene.objects.reverse();
        let index_of = |id: &str| {
            scene
                .objects
                .iter()
                .position(|object| object.id == id)
                .unwrap()
        };
        let cypress = index_of("cypress");
        let slam = index_of("cypress-slam");
        let player = index_of("player-spawn");
        let mut world = WorldTransforms::new(&scene).unwrap();
        let player_pose = world.poses()[player];
        scene.objects[cypress].transform.position = [9.0, -3.0];
        scene.objects[cypress].transform.rotation_degrees = 90.0;
        scene.objects[slam].transform.position = [1.0, 0.0];

        let mut visited = Vec::new();
        let count = world
            .refresh(&scene, &[slam, cypress, slam], |index| visited.push(index))
            .unwrap();
        assert_eq!(count, 2);
        assert_eq!(visited, [cypress, slam]);
        assert_eq!(world.poses(), scene.world_transforms().unwrap());
        assert_eq!(world.poses()[player], player_pose);
    }
}
