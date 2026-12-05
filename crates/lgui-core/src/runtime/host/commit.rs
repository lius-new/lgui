use super::{reconcile::*, *};

/// Mutations and dirty scene sources accumulated while patching host nodes.
#[derive(Default)]
struct CommitScratch {
    mutations: Vec<HostMutation>,
    dirty_scene_sources: HashSet<UiId>,
    compositing_updates: HashMap<UiId, CompositingLayerSpec>,
}

impl HostRuntime {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn commit(
        &mut self,
        tree: &HostTree,
        interaction: &UiInteractionState,
        viewport: UiRect,
        invalidations: &mut InvalidationSet,
    ) -> HostCommit {
        let next_sources = tree
            .nodes()
            .iter()
            .map(|node| node.id.clone())
            .collect::<HashSet<_>>();
        let changes = crate::core::ProjectionChanges {
            changed: next_sources.clone(),
            removed: self
                .sources
                .keys()
                .filter(|source| !next_sources.contains(*source))
                .cloned()
                .collect(),
            structure_changed: true,
            ..crate::core::ProjectionChanges::default()
        };
        self.commit_projection(tree, interaction, viewport, invalidations, changes)
    }

    pub(crate) fn commit_projection(
        &mut self,
        tree: &HostTree,
        interaction: &UiInteractionState,
        viewport: UiRect,
        invalidations: &mut InvalidationSet,
        mut changes: crate::core::ProjectionChanges,
    ) -> HostCommit {
        #[cfg(feature = "diagnostics-timing")]
        let change_scan_started = Instant::now();
        let visibility_sources = self.visibility_sources(tree, &changes);
        changes.changed.extend(visibility_sources.iter().cloned());
        let semantic_changed = changes.changed.clone();
        let semantic_removed = changes.removed.clone();
        let semantic_full = !self.initialized;
        let mut scratch = CommitScratch::default();

        let (kind_changed_sources, scene_structure_changed) =
            self.scene_change_scan(tree, &changes);
        #[cfg(feature = "diagnostics-timing")]
        let change_scan_ms = elapsed_ms(change_scan_started);
        #[cfg(feature = "diagnostics-timing")]
        let node_patch_started = Instant::now();
        self.remove_changed_nodes(&changes, kind_changed_sources, invalidations, &mut scratch);

        let changed_nodes = self.allocate_changed_nodes(tree, &changes);
        let order_changed = self.refresh_paint_order(tree, &changes);

        for node in &changed_nodes {
            self.patch_node(tree, interaction, node, &visibility_sources, &mut scratch);
        }
        self.share_tree_nodes(tree);
        #[cfg(feature = "diagnostics-timing")]
        let node_patch_ms = elapsed_ms(node_patch_started);
        #[cfg(feature = "diagnostics-timing")]
        let scene_reconcile_started = Instant::now();
        let (scene_mutations, scene, reused_scene_nodes, compiled_scene_nodes, _scene_snapshot_ms) =
            self.reconcile_scene(
                tree,
                std::mem::take(&mut scratch.dirty_scene_sources),
                std::mem::take(&mut scratch.compositing_updates),
                order_changed,
                scene_structure_changed,
                invalidations,
            );
        #[cfg(feature = "diagnostics-timing")]
        let scene_reconcile_ms =
            (elapsed_ms(scene_reconcile_started) - _scene_snapshot_ms).max(0.0);
        #[cfg(feature = "diagnostics-timing")]
        let damage_started = Instant::now();
        let mutations = scratch.mutations;
        let damage = self.calculate_damage(viewport, &mutations, invalidations);
        let semantics = self.reconcile_semantics(
            tree,
            semantic_changed,
            semantic_removed,
            interaction.focused.clone(),
            semantic_full,
        );
        #[cfg(feature = "diagnostics-timing")]
        let damage_ms = elapsed_ms(damage_started);
        #[cfg(feature = "diagnostics-timing")]
        let finalize_started = Instant::now();
        self.initialized = true;
        let metrics = HostCommitMetrics {
            host_nodes: self.sources.len(),
            scene_nodes: self.scene.len(),
            visited_host_nodes: changed_nodes.len(),
            compiled_scene_nodes,
            host_mutations: mutations.len(),
            scene_mutations: scene_mutations.len(),
            reused_scene_nodes,
        };
        #[cfg(feature = "diagnostics-timing")]
        let finalize_ms = elapsed_ms(finalize_started);
        HostCommit {
            mutations,
            scene_mutations,
            damage,
            scene,
            metrics,
            semantics,
            #[cfg(feature = "diagnostics-timing")]
            timings: HostCommitTimings {
                change_scan_ms,
                node_patch_ms,
                scene_reconcile_ms,
                scene_snapshot_ms: _scene_snapshot_ms,
                damage_ms,
                finalize_ms,
            },
        }
    }

    /// Returns the nodes to patch (all of them on the first commit) after giving each a host id.
    fn allocate_changed_nodes<'a>(
        &mut self,
        tree: &'a HostTree,
        changes: &crate::core::ProjectionChanges,
    ) -> Vec<&'a std::sync::Arc<crate::core::UiNode>> {
        let changed_nodes = if self.initialized {
            tree.changed_nodes(&changes.changed)
        } else {
            tree.nodes().iter().collect()
        };
        for node in &changed_nodes {
            if !self.sources.contains_key(&node.id) {
                let id = self.allocate(node.id.clone());
                self.sources.insert(node.id.clone(), id);
            }
        }
        changed_nodes
    }

    /// Recomputes the paint order when the structure changed; returns whether it differs.
    fn refresh_paint_order(
        &mut self,
        tree: &HostTree,
        changes: &crate::core::ProjectionChanges,
    ) -> bool {
        if !changes.structure_changed && self.initialized {
            return false;
        }
        let next_order = tree
            .nodes()
            .iter()
            .map(|node| self.sources[&node.id])
            .collect::<Vec<_>>();
        let changed = self.initialized && self.paint_order != next_order;
        self.paint_order = next_order;
        changed
    }

    /// A node that did not change keeps the `Arc` of the frame it last changed in, while the tree
    /// replaced it with an equal node every frame. Pointing the runtime at the tree's copy frees
    /// the older one, so each node is held once instead of twice.
    fn share_tree_nodes(&mut self, tree: &HostTree) {
        for node in tree.nodes() {
            if let Some(&id) = self.sources.get(&node.id) {
                let slot = self.node_mut(id);
                if !std::sync::Arc::ptr_eq(&slot.node, node) {
                    slot.node = std::sync::Arc::clone(node);
                }
            }
        }
    }

    /// A hidden ordinary Group owns no scene root, so its retained descendants must be
    /// invalidated even when their own paint properties are unchanged.
    fn visibility_sources(
        &self,
        tree: &HostTree,
        changes: &crate::core::ProjectionChanges,
    ) -> HashSet<UiId> {
        let mut visibility_sources = HashSet::new();
        fn descendants(tree: &HostTree, id: &UiId, out: &mut HashSet<UiId>) {
            if !out.insert(id.clone()) {
                return;
            }
            if let Some(node) = tree.node(id) {
                for child in &node.children {
                    descendants(tree, child, out);
                }
            }
        }
        for source in &changes.changed {
            if let (Some(id), Some(next)) = (self.sources.get(source), tree.node(source)) {
                let previous = &self.node(*id).node;
                if previous.visibility != next.visibility
                    || previous.overflow_hidden != next.overflow_hidden
                    || previous.inert != next.inert
                    || previous.parent != next.parent
                {
                    descendants(tree, source, &mut visibility_sources);
                }
            }
        }
        visibility_sources
    }

    /// Returns the sources whose node kind changed and whether the scene structure changed.
    fn scene_change_scan(
        &self,
        tree: &HostTree,
        changes: &crate::core::ProjectionChanges,
    ) -> (Vec<UiId>, bool) {
        let kind_changed_sources = changes
            .changed
            .iter()
            .filter_map(|source| {
                let id = self.sources.get(source)?;
                tree.node(source)
                    .is_some_and(|next| self.node(*id).kind != next.kind)
                    .then(|| source.clone())
            })
            .collect::<Vec<_>>();
        let scene_topology_changed = changes.changed.iter().any(|source| {
            let Some(id) = self.sources.get(source) else {
                return false;
            };
            let Some(next) = tree.node(source) else {
                return false;
            };
            let previous = &self.node(*id).node;
            previous.parent != next.parent
                || previous.kind != next.kind
                || previous.render_phase != next.render_phase
                || previous.shadow.is_some() != next.shadow.is_some()
                || previous.overflow.clips() != next.overflow.clips()
        });
        let scene_structure_changed =
            changes.structure_changed || !changes.removed.is_empty() || scene_topology_changed;
        (kind_changed_sources, scene_structure_changed)
    }

    /// Removes the nodes that left the tree or changed kind, recording their damage first.
    fn remove_changed_nodes(
        &mut self,
        changes: &crate::core::ProjectionChanges,
        kind_changed_sources: Vec<UiId>,
        invalidations: &mut InvalidationSet,
        scratch: &mut CommitScratch,
    ) {
        let mut removed_sources = changes.removed.clone();
        removed_sources.extend(kind_changed_sources);
        let removed = removed_sources
            .into_iter()
            .filter_map(|source| self.sources.get(&source).copied().map(|id| (source, id)))
            .collect::<Vec<_>>();
        // Snapshot every removal while the old parent graph is still intact.
        // A projection may remove a parent and its descendants in the same
        // commit, so releasing either one before this pass would leave stale
        // HostNodeIds in the remaining nodes' ancestry.
        for (source, id) in &removed {
            let old_bounds = self.node(*id).paint_bounds;
            if let Some(owner) = self.scene_owner_source(*id) {
                if let Some(bounds) = self
                    .sources
                    .get(&owner)
                    .and_then(|id| self.scene.get(id))
                    .and_then(|scene| super::scene::shadow_bounds(&scene.commands))
                {
                    invalidations.invalidate_rect(bounds);
                }
                scratch.dirty_scene_sources.insert(owner);
            }
            scratch.mutations.push(HostMutation::RemoveNode {
                id: *id,
                source: source.clone(),
                old_bounds,
            });
        }
        for (_, id) in removed {
            self.remove(id);
        }
    }

    /// Brings one retained host node up to date with the tree, recording mutations and the
    /// scene roots that need recompiling.
    fn patch_node(
        &mut self,
        tree: &HostTree,
        interaction: &UiInteractionState,
        node: &std::sync::Arc<crate::core::UiNode>,
        visibility_sources: &HashSet<UiId>,
        scratch: &mut CommitScratch,
    ) {
        let id = self.sources[&node.id];
        let parent = node
            .parent
            .as_ref()
            .and_then(|parent| self.sources.get(parent))
            .copied();
        let children = node
            .children
            .iter()
            .filter_map(|child| self.sources.get(child))
            .copied()
            .collect::<Vec<_>>();
        let flags = interaction.flags_for(&node.id);
        let existing = self.node(id);
        let was_mounted = existing.mounted;
        let old_layout = existing.layout_bounds;
        // Paint bounds are stored in layout space. Damage is in window space, so a node
        // inside a scrolled container is shifted by the offsets of its ancestors.
        let (offset_x, offset_y) = tree.ancestor_content_offset(node);
        let old_paint = existing.paint_bounds.translate(offset_x, offset_y);
        let layout_paint = effective_node_paint_bounds(node);
        let old_parent = existing.parent;
        let old_children = existing.children.clone();
        let old_interaction = existing.interaction;
        let next_paint = layout_paint.translate(offset_x, offset_y);
        let compositing_only = was_mounted
            && !visibility_sources.contains(&node.id)
            && compositing_spec_only_changed(&existing.node, node)
            && !tree.has_shadow_ancestor(&node.id);

        let props = |kind| HostMutation::UpdateProps {
            id,
            source: node.id.clone(),
            kind,
            old_bounds: old_paint,
            new_bounds: next_paint,
        };
        if !was_mounted {
            scratch.mutations.push(HostMutation::InsertNode {
                id,
                source: node.id.clone(),
                bounds: next_paint,
            });
        } else {
            if old_layout != node.layout_rect || old_paint != next_paint {
                scratch.mutations.push(props(HostUpdateKind::Layout));
                if !compositing_only {
                    scratch.dirty_scene_sources.insert(node.id.clone());
                }
            }
            if paint_props_changed(&existing.node, node) || visibility_sources.contains(&node.id) {
                scratch.mutations.push(props(HostUpdateKind::Paint));
                if compositing_only {
                    scratch.compositing_updates.insert(
                        node.id.clone(),
                        node.compositing_layer.expect("compositing layer spec"),
                    );
                } else {
                    scratch.dirty_scene_sources.insert(node.id.clone());
                }
            }
            if old_interaction != flags {
                scratch.mutations.push(props(HostUpdateKind::Interaction));
            }
            if old_parent != parent || old_children != children {
                let bounds = child_structure_damage(
                    self,
                    tree,
                    &old_children,
                    &children,
                    old_paint.union(next_paint),
                );
                scratch.mutations.push(HostMutation::ReorderChildren {
                    id,
                    source: node.id.clone(),
                    bounds,
                });
                scratch.dirty_scene_sources.insert(node.id.clone());
            }
        }

        if !was_mounted {
            scratch.dirty_scene_sources.insert(node.id.clone());
        }

        let current = self.node_mut(id);
        current.parent = parent;
        current.children = children;
        current.interaction = flags;
        current.paint_bounds = layout_paint;
        current.mount(node);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}
