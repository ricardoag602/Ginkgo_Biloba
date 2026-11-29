use std::collections::HashMap;

use crate::{
    BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, CAMERA_2D_COMPONENT, Camera2D, SHAPE_2D_COMPONENT,
    SceneError, SceneObject, Shape2D,
};

pub(crate) struct Hierarchy {
    pub parents: Vec<Option<usize>>,
    pub parent_first: Vec<usize>,
}

pub(crate) fn validate_objects(objects: &[SceneObject]) -> Result<Hierarchy, SceneError> {
    let mut by_id = HashMap::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        if object.id.trim().is_empty() {
            return Err(SceneError::Invalid(format!(
                "scene object {index} needs a nonempty ID"
            )));
        }
        if by_id.insert(object.id.as_str(), index).is_some() {
            return Err(SceneError::Invalid(format!(
                "duplicate object ID {}",
                object.id
            )));
        }
        validate_object_data(object)?;
    }

    let parents: Vec<Option<usize>> = objects
        .iter()
        .map(|object| {
            object
                .parent
                .as_deref()
                .map(|parent| {
                    by_id.get(parent).copied().ok_or_else(|| {
                        SceneError::Invalid(format!(
                            "object {} references missing parent {parent}",
                            object.id
                        ))
                    })
                })
                .transpose()
        })
        .collect::<Result<_, _>>()?;

    let parent_first = parent_first_order(objects, &parents)?;
    Ok(Hierarchy {
        parents,
        parent_first,
    })
}

fn validate_object_data(object: &SceneObject) -> Result<(), SceneError> {
    let transform = object.transform;
    let finite = transform
        .position
        .into_iter()
        .chain(transform.scale)
        .all(f32::is_finite);
    if !finite || !transform.rotation_degrees.is_finite() {
        return Err(SceneError::Invalid(format!(
            "object {} has a non-finite transform",
            object.id
        )));
    }
    if let Some(camera) = object.component::<Camera2D>(CAMERA_2D_COMPONENT)? {
        if !positive_finite(camera.zoom) {
            return Err(SceneError::Invalid(format!(
                "camera {} needs a positive, finite zoom",
                object.id
            )));
        }
    }
    if let Some(collider) = object.component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)? {
        if !collider.size.into_iter().all(positive_finite) {
            return Err(SceneError::Invalid(format!(
                "box collider on {} needs a positive, finite width and height",
                object.id
            )));
        }
    }
    if let Some(shape) = object.component::<Shape2D>(SHAPE_2D_COMPONENT)? {
        if !shape.size.into_iter().all(positive_finite) {
            return Err(SceneError::Invalid(format!(
                "shape on {} needs a positive, finite width and height",
                object.id
            )));
        }
    }
    Ok(())
}

fn positive_finite(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

#[derive(Clone, Copy)]
enum Visit {
    Unseen,
    InCurrentChain,
    Checked,
}

fn parent_first_order(
    objects: &[SceneObject],
    parents: &[Option<usize>],
) -> Result<Vec<usize>, SceneError> {
    let mut visits = vec![Visit::Unseen; parents.len()];
    let mut chain = Vec::new();
    let mut order = Vec::with_capacity(parents.len());
    for start in 0..parents.len() {
        let mut next = Some(start);
        while let Some(index) = next {
            match visits[index] {
                Visit::Checked => break,
                Visit::InCurrentChain => {
                    return Err(SceneError::Invalid(format!(
                        "parent cycle includes object {}",
                        objects[index].id
                    )));
                }
                Visit::Unseen => {
                    visits[index] = Visit::InCurrentChain;
                    chain.push(index);
                    next = parents[index];
                }
            }
        }
        for index in chain.drain(..).rev() {
            visits[index] = Visit::Checked;
            order.push(index);
        }
    }
    Ok(order)
}
