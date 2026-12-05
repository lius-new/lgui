use super::*;

/// Collects dirty regions together with the reasons and per-node details that explain them.
struct DamageBuilder {
    dirty: DirtyRegionSet,
    reasons: Vec<DamageReason>,
    details: Vec<DamageDetail>,
}

impl DamageBuilder {
    fn new(viewport: UiRect) -> Self {
        Self {
            dirty: DirtyRegionSet::new(viewport),
            reasons: Vec::new(),
            details: Vec::new(),
        }
    }

    fn record(
        &mut self,
        reason: DamageReason,
        node_id: Option<UiId>,
        old_bounds: Option<UiRect>,
        new_bounds: Option<UiRect>,
        rects: Vec<UiRect>,
    ) {
        self.reasons.push(reason);
        self.details.push(DamageDetail {
            reason,
            node_id,
            old_bounds,
            new_bounds,
            rects,
        });
    }

    fn mutation(&mut self, mutation: &HostMutation) {
        match mutation {
            HostMutation::InsertNode { source, bounds, .. } => {
                self.dirty.add(*bounds);
                self.record(
                    DamageReason::Insert,
                    Some(source.clone()),
                    None,
                    Some(*bounds),
                    vec![*bounds],
                );
            }
            HostMutation::RemoveNode {
                source, old_bounds, ..
            } => {
                self.dirty.add(*old_bounds);
                self.record(
                    DamageReason::Remove,
                    Some(source.clone()),
                    Some(*old_bounds),
                    None,
                    vec![*old_bounds],
                );
            }
            HostMutation::UpdateProps {
                source,
                kind,
                old_bounds,
                new_bounds,
                ..
            } => self.update_props(source, *kind, *old_bounds, *new_bounds),
            HostMutation::ReorderChildren { source, bounds, .. } => {
                self.dirty.add(*bounds);
                self.record(
                    DamageReason::Structure,
                    Some(source.clone()),
                    Some(*bounds),
                    Some(*bounds),
                    vec![*bounds],
                );
            }
        }
    }

    fn update_props(
        &mut self,
        source: &UiId,
        kind: HostUpdateKind,
        old_bounds: UiRect,
        new_bounds: UiRect,
    ) {
        // Hover, press and focus flags are interaction state only. The scene
        // compiler never reads them, so a node's pixels are the same before
        // and after the flag changes. Damaging the node's whole paint bounds
        // repainted every large hover target (a page-sized container) each
        // time the pointer crossed it. Visual changes caused by interaction
        // reach the host as Paint or Layout updates, which still damage.
        let paints = !matches!(kind, HostUpdateKind::Interaction);
        if paints {
            self.dirty.add(old_bounds);
            self.dirty.add(new_bounds);
        }
        let reason = match kind {
            HostUpdateKind::Layout => DamageReason::Layout,
            HostUpdateKind::Paint => DamageReason::Paint,
            HostUpdateKind::Interaction => DamageReason::Interaction,
        };
        let rects = if paints {
            vec![old_bounds, new_bounds]
        } else {
            Vec::new()
        };
        self.record(
            reason,
            Some(source.clone()),
            Some(old_bounds),
            Some(new_bounds),
            rects,
        );
    }

    fn finish(mut self) -> DamageReport {
        if self.reasons.is_empty() {
            self.record(DamageReason::Clean, None, None, None, Vec::new());
        }
        DamageReport {
            dirty: self.dirty,
            reasons: self.reasons,
            details: self.details,
        }
    }
}

impl HostRuntime {
    pub(super) fn calculate_damage(
        &self,
        viewport: UiRect,
        mutations: &[HostMutation],
        invalidations: &mut InvalidationSet,
    ) -> DamageReport {
        let mut damage = DamageBuilder::new(viewport);
        if !self.initialized {
            damage.dirty.mark_full_with_reason("first-commit");
            damage.record(
                DamageReason::FirstCommit,
                None,
                None,
                Some(viewport),
                vec![viewport],
            );
        }
        for mutation in mutations {
            damage.mutation(mutation);
        }
        for request in invalidations.drain() {
            self.apply_invalidation(&mut damage, request);
            damage.reasons.push(DamageReason::Explicit);
        }
        damage.finish()
    }

    fn apply_invalidation(&self, damage: &mut DamageBuilder, request: InvalidationRequest) {
        match request {
            InvalidationRequest::All | InvalidationRequest::Route => {
                damage.dirty.mark_full_with_reason("explicit");
            }
            InvalidationRequest::Rect(rect) => damage.dirty.add(rect),
            InvalidationRequest::Node(source)
            | InvalidationRequest::Animation { id: source, .. } => {
                if let Some(id) = self.sources.get(&source) {
                    damage.dirty.add(self.node(*id).paint_bounds);
                }
            }
        }
    }
}
