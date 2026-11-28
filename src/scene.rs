use std::sync::atomic::{AtomicU64, Ordering};

use crate::mesh::{InstancedMesh, Mesh};

static NEXT_OBJECT_ID: AtomicU64 = AtomicU64::new(1);

/// Opaque handle returned when adding an object to a `Scene`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ObjectId(u64);

/// An object stored in a `Scene`.
#[derive(Clone, Debug)]
pub enum SceneObject {
    Mesh(Mesh),
    InstancedMesh(InstancedMesh),
}

impl From<Mesh> for SceneObject {
    fn from(mesh: Mesh) -> Self {
        Self::Mesh(mesh)
    }
}

impl From<InstancedMesh> for SceneObject {
    fn from(mesh: InstancedMesh) -> Self {
        Self::InstancedMesh(mesh)
    }
}

/// Flat container holding `Mesh` and `InstancedMesh` objects in insertion order.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    objects: Vec<(ObjectId, SceneObject)>,
}

impl Scene {
    /// Creates an empty `Scene`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a `Mesh` or `InstancedMesh` to the scene and returns its `ObjectId`.
    pub fn add(&mut self, object: impl Into<SceneObject>) -> ObjectId {
        let id = ObjectId(NEXT_OBJECT_ID.fetch_add(1, Ordering::Relaxed));
        self.objects.push((id, object.into()));
        id
    }

    /// Adds a `Mesh` to the scene and returns its `ObjectId`.
    pub fn add_mesh(&mut self, mesh: Mesh) -> ObjectId {
        self.add(SceneObject::Mesh(mesh))
    }

    /// Adds an `InstancedMesh` to the scene and returns its `ObjectId`.
    pub fn add_instanced_mesh(&mut self, mesh: InstancedMesh) -> ObjectId {
        self.add(SceneObject::InstancedMesh(mesh))
    }

    /// Removes the object with the given `ObjectId`, returning it if found.
    pub fn remove(&mut self, id: ObjectId) -> Option<SceneObject> {
        let pos = self.objects.iter().position(|(obj_id, _)| *obj_id == id)?;
        Some(self.objects.remove(pos).1)
    }

    pub fn get(&self, id: ObjectId) -> Option<&SceneObject> {
        self.objects
            .iter()
            .find(|(obj_id, _)| *obj_id == id)
            .map(|(_, obj)| obj)
    }

    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject> {
        self.objects
            .iter_mut()
            .find(|(obj_id, _)| *obj_id == id)
            .map(|(_, obj)| obj)
    }

    pub fn get_mesh(&self, id: ObjectId) -> Option<&Mesh> {
        match self.get(id)? {
            SceneObject::Mesh(mesh) => Some(mesh),
            SceneObject::InstancedMesh(_) => None,
        }
    }

    pub fn get_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh> {
        match self.get_mut(id)? {
            SceneObject::Mesh(mesh) => Some(mesh),
            SceneObject::InstancedMesh(_) => None,
        }
    }

    pub fn get_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh> {
        match self.get(id)? {
            SceneObject::InstancedMesh(mesh) => Some(mesh),
            SceneObject::Mesh(_) => None,
        }
    }

    pub fn get_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh> {
        match self.get_mut(id)? {
            SceneObject::InstancedMesh(mesh) => Some(mesh),
            SceneObject::Mesh(_) => None,
        }
    }

    pub fn clear(&mut self) {
        self.objects.clear();
    }

    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (ObjectId, &SceneObject)> {
        self.objects.iter().map(|(id, obj)| (*id, obj))
    }

    pub fn objects(&self) -> impl Iterator<Item = &SceneObject> {
        self.objects.iter().map(|(_, obj)| obj)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometries::PlaneGeometry;
    use crate::materials::MeshBasicMaterial;

    #[test]
    fn scene_add_get_and_remove() {
        let mut scene = Scene::new();
        assert!(scene.is_empty());

        let geo = PlaneGeometry::new(10.0, 10.0);
        let mesh_id = scene.add_mesh(Mesh::new(geo.clone(), MeshBasicMaterial::new()));
        let inst_id =
            scene.add_instanced_mesh(InstancedMesh::new(geo, MeshBasicMaterial::new(), 4));

        assert_eq!(scene.len(), 2);
        assert!(scene.get_mesh(mesh_id).is_some());
        assert!(scene.get_instanced_mesh(inst_id).is_some());

        scene.get_mesh_mut(mesh_id).unwrap().visible = false;
        assert!(!scene.get_mesh(mesh_id).unwrap().visible);

        assert!(scene.remove(mesh_id).is_some());
        assert_eq!(scene.len(), 1);
        assert!(scene.get(mesh_id).is_none());
    }
}
