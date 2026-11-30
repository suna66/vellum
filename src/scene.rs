use std::sync::atomic::{AtomicU64, Ordering};

use glam::{Mat4, Vec2, Vec3};

use crate::mesh::{compose_transform_2d, InstancedMesh, Mesh};

static NEXT_OBJECT_ID: AtomicU64 = AtomicU64::new(1);

fn next_object_id() -> ObjectId {
    ObjectId(NEXT_OBJECT_ID.fetch_add(1, Ordering::Relaxed))
}

/// Opaque handle returned when adding an object to a `Scene` or `Group`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ObjectId(u64);

/// An object stored in a `Scene` or `Group`.
#[derive(Clone, Debug)]
pub enum SceneObject {
    Mesh(Mesh),
    InstancedMesh(InstancedMesh),
    Group(Group),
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

impl From<Group> for SceneObject {
    fn from(group: Group) -> Self {
        Self::Group(group)
    }
}

impl SceneObject {
    pub fn as_mesh(&self) -> Option<&Mesh> {
        match self {
            Self::Mesh(mesh) => Some(mesh),
            Self::InstancedMesh(_) | Self::Group(_) => None,
        }
    }

    pub fn as_mesh_mut(&mut self) -> Option<&mut Mesh> {
        match self {
            Self::Mesh(mesh) => Some(mesh),
            Self::InstancedMesh(_) | Self::Group(_) => None,
        }
    }

    pub fn as_instanced_mesh(&self) -> Option<&InstancedMesh> {
        match self {
            Self::InstancedMesh(mesh) => Some(mesh),
            Self::Mesh(_) | Self::Group(_) => None,
        }
    }

    pub fn as_instanced_mesh_mut(&mut self) -> Option<&mut InstancedMesh> {
        match self {
            Self::InstancedMesh(mesh) => Some(mesh),
            Self::Mesh(_) | Self::Group(_) => None,
        }
    }

    pub fn as_group(&self) -> Option<&Group> {
        match self {
            Self::Group(group) => Some(group),
            Self::Mesh(_) | Self::InstancedMesh(_) => None,
        }
    }

    pub fn as_group_mut(&mut self) -> Option<&mut Group> {
        match self {
            Self::Group(group) => Some(group),
            Self::Mesh(_) | Self::InstancedMesh(_) => None,
        }
    }

    pub fn model_matrix(&self) -> Mat4 {
        match self {
            Self::Mesh(mesh) => mesh.model_matrix(),
            Self::InstancedMesh(mesh) => mesh.model_matrix(),
            Self::Group(group) => group.model_matrix(),
        }
    }
}

fn find_in_slice(objects: &[(ObjectId, SceneObject)], id: ObjectId) -> Option<&SceneObject> {
    for (obj_id, obj) in objects {
        if *obj_id == id {
            return Some(obj);
        }
        if let SceneObject::Group(group) = obj {
            if let Some(found) = find_in_slice(&group.children, id) {
                return Some(found);
            }
        }
    }
    None
}

fn find_mut_in_slice(
    objects: &mut [(ObjectId, SceneObject)],
    id: ObjectId,
) -> Option<&mut SceneObject> {
    for (obj_id, obj) in objects {
        if *obj_id == id {
            return Some(obj);
        }
        if let SceneObject::Group(group) = obj {
            if let Some(found) = find_mut_in_slice(&mut group.children, id) {
                return Some(found);
            }
        }
    }
    None
}

fn find_world_matrix(
    objects: &[(ObjectId, SceneObject)],
    target_id: ObjectId,
    parent_world: Mat4,
) -> Option<Mat4> {
    for (obj_id, obj) in objects {
        let world = parent_world * obj.model_matrix();
        if *obj_id == target_id {
            return Some(world);
        }
        if let SceneObject::Group(group) = obj {
            if let Some(found) = find_world_matrix(&group.children, target_id, world) {
                return Some(found);
            }
        }
    }
    None
}

/// Hierarchical container node (equivalent to `THREE.Group`) that propagates its transform
/// and visibility to child `Mesh`, `InstancedMesh`, and nested `Group` objects.
#[derive(Clone, Debug)]
pub struct Group {
    pub position: Vec3,
    pub rotation_z: f32,
    pub scale: Vec2,
    pub visible: bool,
    children: Vec<(ObjectId, SceneObject)>,
}

impl Default for Group {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation_z: 0.0,
            scale: Vec2::ONE,
            visible: true,
            children: Vec::new(),
        }
    }
}

impl Group {
    /// Creates an empty `Group` with default transform (`position = 0`, `rotation_z = 0`, `scale = 1`, `visible = true`).
    pub fn new() -> Self {
        Self::default()
    }

    pub fn model_matrix(&self) -> Mat4 {
        compose_transform_2d(self.position, self.rotation_z, self.scale)
    }

    /// Adds a `Mesh`, `InstancedMesh`, or `Group` as a child and returns its `ObjectId`.
    pub fn add(&mut self, object: impl Into<SceneObject>) -> ObjectId {
        let id = next_object_id();
        self.children.push((id, object.into()));
        id
    }

    pub fn add_mesh(&mut self, mesh: Mesh) -> ObjectId {
        self.add(SceneObject::Mesh(mesh))
    }

    pub fn add_instanced_mesh(&mut self, mesh: InstancedMesh) -> ObjectId {
        self.add(SceneObject::InstancedMesh(mesh))
    }

    pub fn add_group(&mut self, group: Group) -> ObjectId {
        self.add(SceneObject::Group(group))
    }

    /// Removes the direct child with the given `ObjectId`, returning it if found.
    pub fn remove(&mut self, id: ObjectId) -> Option<SceneObject> {
        let pos = self.children.iter().position(|(obj_id, _)| *obj_id == id)?;
        Some(self.children.remove(pos).1)
    }

    pub fn get(&self, id: ObjectId) -> Option<&SceneObject> {
        self.children
            .iter()
            .find(|(obj_id, _)| *obj_id == id)
            .map(|(_, obj)| obj)
    }

    pub fn get_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject> {
        self.children
            .iter_mut()
            .find(|(obj_id, _)| *obj_id == id)
            .map(|(_, obj)| obj)
    }

    pub fn get_mesh(&self, id: ObjectId) -> Option<&Mesh> {
        self.get(id)?.as_mesh()
    }

    pub fn get_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh> {
        self.get_mut(id)?.as_mesh_mut()
    }

    pub fn get_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh> {
        self.get(id)?.as_instanced_mesh()
    }

    pub fn get_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh> {
        self.get_mut(id)?.as_instanced_mesh_mut()
    }

    pub fn get_group(&self, id: ObjectId) -> Option<&Group> {
        self.get(id)?.as_group()
    }

    pub fn get_group_mut(&mut self, id: ObjectId) -> Option<&mut Group> {
        self.get_mut(id)?.as_group_mut()
    }

    /// Recursively searches this group and nested groups for `id`.
    pub fn find(&self, id: ObjectId) -> Option<&SceneObject> {
        find_in_slice(&self.children, id)
    }

    /// Recursively searches this group and nested groups for `id`.
    pub fn find_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject> {
        find_mut_in_slice(&mut self.children, id)
    }

    pub fn find_mesh(&self, id: ObjectId) -> Option<&Mesh> {
        self.find(id)?.as_mesh()
    }

    pub fn find_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh> {
        self.find_mut(id)?.as_mesh_mut()
    }

    pub fn find_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh> {
        self.find(id)?.as_instanced_mesh()
    }

    pub fn find_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh> {
        self.find_mut(id)?.as_instanced_mesh_mut()
    }

    pub fn find_group(&self, id: ObjectId) -> Option<&Group> {
        self.find(id)?.as_group()
    }

    pub fn find_group_mut(&mut self, id: ObjectId) -> Option<&mut Group> {
        self.find_mut(id)?.as_group_mut()
    }

    /// Computes the accumulated transform matrix of descendant `id` relative to this group's parent.
    pub fn world_matrix(&self, id: ObjectId) -> Option<Mat4> {
        find_world_matrix(&self.children, id, self.model_matrix())
    }

    pub fn clear(&mut self) {
        self.children.clear();
    }

    pub fn len(&self) -> usize {
        self.children.len()
    }

    pub fn is_empty(&self) -> bool {
        self.children.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (ObjectId, &SceneObject)> {
        self.children.iter().map(|(id, obj)| (*id, obj))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (ObjectId, &mut SceneObject)> {
        self.children.iter_mut().map(|(id, obj)| (*id, obj))
    }

    pub fn children(&self) -> impl Iterator<Item = &SceneObject> {
        self.children.iter().map(|(_, obj)| obj)
    }

    pub fn children_mut(&mut self) -> impl Iterator<Item = &mut SceneObject> {
        self.children.iter_mut().map(|(_, obj)| obj)
    }
}

/// Scene container holding `Mesh`, `InstancedMesh`, and `Group` objects in insertion order.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    objects: Vec<(ObjectId, SceneObject)>,
}

impl Scene {
    /// Creates an empty `Scene`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a `Mesh`, `InstancedMesh`, or `Group` to the scene and returns its `ObjectId`.
    pub fn add(&mut self, object: impl Into<SceneObject>) -> ObjectId {
        let id = next_object_id();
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

    /// Adds a `Group` to the scene and returns its `ObjectId`.
    pub fn add_group(&mut self, group: Group) -> ObjectId {
        self.add(SceneObject::Group(group))
    }

    /// Removes the direct child object with the given `ObjectId`, returning it if found.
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
        self.get(id)?.as_mesh()
    }

    pub fn get_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh> {
        self.get_mut(id)?.as_mesh_mut()
    }

    pub fn get_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh> {
        self.get(id)?.as_instanced_mesh()
    }

    pub fn get_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh> {
        self.get_mut(id)?.as_instanced_mesh_mut()
    }

    pub fn get_group(&self, id: ObjectId) -> Option<&Group> {
        self.get(id)?.as_group()
    }

    pub fn get_group_mut(&mut self, id: ObjectId) -> Option<&mut Group> {
        self.get_mut(id)?.as_group_mut()
    }

    /// Recursively searches the scene and any nested `Group`s for `id`.
    pub fn find(&self, id: ObjectId) -> Option<&SceneObject> {
        find_in_slice(&self.objects, id)
    }

    /// Recursively searches the scene and any nested `Group`s for `id`.
    pub fn find_mut(&mut self, id: ObjectId) -> Option<&mut SceneObject> {
        find_mut_in_slice(&mut self.objects, id)
    }

    pub fn find_mesh(&self, id: ObjectId) -> Option<&Mesh> {
        self.find(id)?.as_mesh()
    }

    pub fn find_mesh_mut(&mut self, id: ObjectId) -> Option<&mut Mesh> {
        self.find_mut(id)?.as_mesh_mut()
    }

    pub fn find_instanced_mesh(&self, id: ObjectId) -> Option<&InstancedMesh> {
        self.find(id)?.as_instanced_mesh()
    }

    pub fn find_instanced_mesh_mut(&mut self, id: ObjectId) -> Option<&mut InstancedMesh> {
        self.find_mut(id)?.as_instanced_mesh_mut()
    }

    pub fn find_group(&self, id: ObjectId) -> Option<&Group> {
        self.find(id)?.as_group()
    }

    pub fn find_group_mut(&mut self, id: ObjectId) -> Option<&mut Group> {
        self.find_mut(id)?.as_group_mut()
    }

    /// Computes the world transform matrix for `id`, including all ancestor `Group` transforms.
    pub fn world_matrix(&self, id: ObjectId) -> Option<Mat4> {
        find_world_matrix(&self.objects, id, Mat4::IDENTITY)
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

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (ObjectId, &mut SceneObject)> {
        self.objects.iter_mut().map(|(id, obj)| (*id, obj))
    }

    pub fn objects(&self) -> impl Iterator<Item = &SceneObject> {
        self.objects.iter().map(|(_, obj)| obj)
    }

    pub fn objects_mut(&mut self) -> impl Iterator<Item = &mut SceneObject> {
        self.objects.iter_mut().map(|(_, obj)| obj)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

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

    #[test]
    fn group_hierarchy_add_find_and_remove() {
        let mut scene = Scene::new();
        let geo = PlaneGeometry::new(10.0, 10.0);

        let mut parent = Group::new();
        let mut child = Group::new();
        let leaf_id = child.add_mesh(Mesh::new(geo, MeshBasicMaterial::new()));
        let child_id = parent.add_group(child);
        let parent_id = scene.add_group(parent);

        assert!(scene.get(leaf_id).is_none());
        assert!(scene.find(leaf_id).is_some());
        assert!(scene.find_group(child_id).is_some());
        assert!(scene.find_mesh(leaf_id).is_some());

        scene.find_mesh_mut(leaf_id).unwrap().visible = false;
        assert!(!scene.find_mesh(leaf_id).unwrap().visible);

        let removed = scene.get_group_mut(parent_id).unwrap().remove(child_id);
        assert!(removed.is_some());
        assert!(scene.find(leaf_id).is_none());
    }

    #[test]
    fn group_world_matrix_propagates_transforms() {
        let mut scene = Scene::new();
        let geo = PlaneGeometry::new(10.0, 10.0);

        let mut root = Group::new();
        root.position = Vec3::new(100.0, 50.0, 0.0);
        root.scale = Vec2::new(-1.0, 1.0);

        let mut child = Group::new();
        child.position = Vec3::new(10.0, 0.0, 0.0);
        child.rotation_z = FRAC_PI_2;

        let mut mesh = Mesh::new(geo, MeshBasicMaterial::new());
        mesh.position = Vec3::new(5.0, 0.0, 0.0);

        let mesh_id = child.add_mesh(mesh);
        root.add_group(child);
        scene.add_group(root);

        let world = scene.world_matrix(mesh_id).expect("mesh should be found");
        // Local origin (0,0,0) -> child (+5,0,0) rotated +90deg -> (0,5,0) -> + (10,0,0) -> (10,5,0)
        // -> root scale (-1, 1) -> (-10, 5, 0) -> + (100, 50, 0) -> (90, 55, 0)
        let p = world.transform_point3(Vec3::ZERO);
        assert!((p.x - 90.0).abs() < 1e-4);
        assert!((p.y - 55.0).abs() < 1e-4);
        assert!(p.z.abs() < 1e-4);
    }
}
