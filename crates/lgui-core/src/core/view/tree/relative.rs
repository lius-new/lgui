use super::*;
use crate::core::RelativeRelation;

/// One node that asks to be placed relative to another: id, public id, staging parent, request.
type Placed = (
    UiId,
    Option<std::sync::Arc<str>>,
    Option<UiId>,
    crate::core::RelativePlacement,
);

/// Mutable bookkeeping while placements are resolved in dependency order.
struct PlacementState {
    /// Every placed node; targets in this set must resolve before their dependants.
    ids: HashSet<UiId>,
    /// Planned child lists of the parents touched so far.
    children: HashMap<UiId, Vec<UiId>>,
    /// Planned parent of each placed node (`None` once it falls back to no parent).
    parents: HashMap<UiId, Option<UiId>>,
    resolved: HashSet<UiId>,
}

impl HostTree {
    /// Resolve after native projection, before layout. Missing targets remain
    /// under their original staging parent; identities and callbacks survive.
    pub fn resolve_relative_placements(&mut self) -> bool {
        let mut placed = self.placed_nodes();
        if placed.is_empty() {
            return false;
        }
        let public_ids: HashMap<_, _> = self
            .nodes
            .iter()
            .filter_map(|node| {
                node.public_id
                    .clone()
                    .map(|public| (public, node.id.clone()))
            })
            .collect();
        placed.sort_by(|a, b| {
            (a.3.order, a.1.as_deref().unwrap_or(a.0.as_str()))
                .cmp(&(b.3.order, b.1.as_deref().unwrap_or(b.0.as_str())))
        });
        let mut state = self.placement_state(&placed);
        let mut pending: Vec<_> = placed.iter().collect();
        while !pending.is_empty() {
            let mut progress = false;
            pending.retain(|placed| {
                let resolved = self.try_place(&mut state, &public_ids, placed);
                progress |= resolved;
                !resolved
            });
            if !progress {
                // Cycles and targets depending on a cycle stay hidden in staging.
                for (id, _, source, _) in pending.drain(..) {
                    if let Some(parent) = source {
                        state
                            .children
                            .entry(parent.clone())
                            .or_default()
                            .push(id.clone());
                    }
                }
            }
        }
        self.apply_placements(placed, state)
    }

    fn placed_nodes(&self) -> Vec<Placed> {
        self.nodes
            .iter()
            .filter_map(|node| {
                node.placement.clone().map(|placement| {
                    (
                        node.id.clone(),
                        node.public_id.clone(),
                        node.placement_source.clone(),
                        placement,
                    )
                })
            })
            .collect()
    }

    /// Seeds the child lists of every current and staging parent without the placed nodes.
    fn placement_state(&self, placed: &[Placed]) -> PlacementState {
        let ids: HashSet<_> = placed.iter().map(|p| p.0.clone()).collect();
        let mut state = PlacementState {
            ids,
            children: HashMap::new(),
            parents: HashMap::new(),
            resolved: HashSet::new(),
        };
        for (id, _, source, _) in placed {
            for parent in [
                self.node(id).and_then(|node| node.parent.as_ref()),
                source.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                self.ensure_siblings(&state.ids, &mut state.children, parent);
            }
        }
        for (id, _, source, _) in placed {
            state.parents.insert(id.clone(), source.clone());
        }
        state
    }

    /// The planned child list of `parent`, seeded from the tree without placed nodes.
    fn ensure_siblings<'a>(
        &self,
        ids: &HashSet<UiId>,
        children: &'a mut HashMap<UiId, Vec<UiId>>,
        parent: &UiId,
    ) -> &'a mut Vec<UiId> {
        children.entry(parent.clone()).or_insert_with(|| {
            self.node(parent).map_or_else(Vec::new, |node| {
                node.children
                    .iter()
                    .filter(|child| !ids.contains(*child))
                    .cloned()
                    .collect()
            })
        })
    }

    /// Places one node unless it still waits for a placed target; returns whether it resolved.
    fn try_place(
        &self,
        state: &mut PlacementState,
        public_ids: &HashMap<std::sync::Arc<str>, UiId>,
        (id, _, source, placement): &Placed,
    ) -> bool {
        let target = public_ids
            .get(placement.target.as_ref())
            .and_then(|id| self.node(id));
        if target.is_some_and(|target| {
            state.ids.contains(&target.id) && !state.resolved.contains(&target.id)
        }) {
            return false;
        }
        let destination =
            target.and_then(|target| self.placement_destination(state, id, placement, target));
        let (parent, target) = destination
            .map(|(p, t)| (Some(p), Some(t)))
            .unwrap_or((source.clone(), None));
        if let Some(parent) = &parent {
            let siblings = self.ensure_siblings(&state.ids, &mut state.children, parent);
            let index = placement_index(siblings, &state.ids, target.as_ref(), placement.relation);
            siblings.insert(index, id.clone());
        }
        state.parents.insert(id.clone(), parent);
        state.resolved.insert(id.clone());
        true
    }

    /// The (parent, target) pair a placement resolves to, or `None` when the target cannot host
    /// it: collapsed, not a container for `Append`, or placing it would create a cycle.
    fn placement_destination(
        &self,
        state: &PlacementState,
        id: &UiId,
        placement: &crate::core::RelativePlacement,
        target: &UiNode,
    ) -> Option<(UiId, UiId)> {
        if target.visibility == crate::core::Visibility::Collapsed {
            return None;
        }
        if placement.relation == RelativeRelation::Append
            && !matches!(
                target.kind,
                crate::core::UiNodeKind::Root
                    | crate::core::UiNodeKind::Group
                    | crate::core::UiNodeKind::Panel
                    | crate::core::UiNodeKind::Button
            )
        {
            return None;
        }
        let parent = if placement.relation == RelativeRelation::Append {
            Some(target.id.clone())
        } else {
            state
                .parents
                .get(&target.id)
                .cloned()
                .unwrap_or_else(|| target.parent.clone())
        }?;
        let mut ancestor = Some(parent.clone());
        let mut seen = HashSet::new();
        while let Some(current) = ancestor {
            if current == *id || !seen.insert(current.clone()) {
                return None;
            }
            ancestor = state
                .parents
                .get(&current)
                .cloned()
                .unwrap_or_else(|| self.node(&current).and_then(|node| node.parent.clone()));
        }
        Some((parent, target.id.clone()))
    }

    /// Writes the planned parents and child lists back; returns whether anything changed.
    fn apply_placements(&mut self, placed: Vec<Placed>, mut state: PlacementState) -> bool {
        let mut changed = false;
        for (id, _, _, _) in placed {
            let parent = state.parents.remove(&id).flatten();
            if self.node(&id).is_some_and(|node| node.parent != parent) {
                self.node_mut(&id).unwrap().parent = parent;
                changed = true;
            }
        }
        for (parent, next) in state.children {
            if self.node(&parent).is_some_and(|node| node.children != next) {
                self.set_children(&parent, next);
                changed = true;
            }
        }
        if changed {
            self.projection_changes.structure_changed = true;
        }
        changed
    }
}

/// Where in `siblings` a node placed relative to `target` goes.
fn placement_index(
    siblings: &[UiId],
    placed_ids: &HashSet<UiId>,
    target: Option<&UiId>,
    relation: RelativeRelation,
) -> usize {
    match (target, relation) {
        (Some(target), RelativeRelation::Before) => siblings
            .iter()
            .position(|s| s == target)
            .unwrap_or(siblings.len()),
        (Some(target), RelativeRelation::After) => {
            let at = siblings
                .iter()
                .position(|s| s == target)
                .map_or(siblings.len(), |at| at + 1);
            at + siblings[at..]
                .iter()
                .take_while(|s| placed_ids.contains(*s))
                .count()
        }
        _ => siblings.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{RelativePlacement, UiNodeKind, Visibility};
    fn id(value: &str) -> UiId {
        UiId::owned(value.to_owned())
    }
    fn fixture() -> HostTree {
        let mut tree = HostTree::new();
        tree.push(UiNode::new(
            id("root"),
            UiNodeKind::Group,
            UiRect::default(),
        ));
        tree.push(
            UiNode::new(id("target"), UiNodeKind::Group, UiRect::default())
                .parent(id("root"))
                .public_id("arbitrary.native"),
        );
        tree.push(
            UiNode::new(id("stage"), UiNodeKind::Group, UiRect::default())
                .parent(id("root"))
                .visibility(Visibility::Collapsed),
        );
        tree
    }
    fn insert(
        tree: &mut HostTree,
        name: &str,
        target: &str,
        relation: RelativeRelation,
        order: i32,
    ) {
        let mut node = UiNode::new(id(name), UiNodeKind::Group, UiRect::default())
            .parent(id("stage"))
            .public_id(name);
        node.placement_source = Some(id("stage"));
        node.placement = Some(RelativePlacement {
            target: target.into(),
            relation,
            order,
        });
        tree.push(node);
    }
    #[test]
    fn relative_order_is_stable_and_repeated_projection_is_idempotent() {
        let mut tree = fixture();
        insert(
            &mut tree,
            "b",
            "arbitrary.native",
            RelativeRelation::Before,
            5,
        );
        insert(
            &mut tree,
            "a",
            "arbitrary.native",
            RelativeRelation::Before,
            5,
        );
        insert(
            &mut tree,
            "c",
            "arbitrary.native",
            RelativeRelation::After,
            -10,
        );
        tree.resolve_relative_placements();
        assert_eq!(
            tree.node(&id("root")).unwrap().children,
            vec![id("a"), id("b"), id("target"), id("c"), id("stage")]
        );
        assert!(!tree.resolve_relative_placements());
    }
    #[test]
    fn missing_targets_rebind_and_owned_relative_targets_resolve_in_dependency_order() {
        let mut tree = fixture();
        insert(&mut tree, "child", "parent", RelativeRelation::Before, -1);
        insert(
            &mut tree,
            "parent",
            "future.component",
            RelativeRelation::Before,
            1,
        );
        tree.resolve_relative_placements();
        assert_eq!(tree.node(&id("parent")).unwrap().parent, Some(id("stage")));
        tree.push(
            UiNode::new(id("future"), UiNodeKind::Group, UiRect::default())
                .parent(id("root"))
                .public_id("future.component"),
        );
        tree.resolve_relative_placements();
        let siblings = &tree.node(&id("root")).unwrap().children;
        let at = siblings
            .iter()
            .position(|node| *node == id("future"))
            .unwrap();
        assert_eq!(&siblings[at - 2..at], &[id("child"), id("parent")]);
        tree.remove_ids(&HashSet::from([id("future")]));
        tree.resolve_relative_placements();
        assert_eq!(tree.node(&id("child")).unwrap().parent, Some(id("stage")));
    }
    #[test]
    fn relative_cycles_return_to_staging_without_changing_identity() {
        let mut tree = fixture();
        insert(&mut tree, "one", "two", RelativeRelation::Append, 0);
        insert(&mut tree, "two", "one", RelativeRelation::Append, 0);
        tree.resolve_relative_placements();
        assert_eq!(tree.node(&id("one")).unwrap().parent, Some(id("stage")));
        assert_eq!(tree.node(&id("two")).unwrap().parent, Some(id("stage")));
        assert_eq!(tree.node(&id("stage")).unwrap().children.len(), 2);
    }
}
