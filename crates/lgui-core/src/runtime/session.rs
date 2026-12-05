use std::sync::Arc;
#[cfg(feature = "diagnostics-timing")]
use std::time::Instant;

use super::{
    frame::InvalidationSet,
    host::{HostCommit, HostRuntime},
};
use crate::core::UiRect;
use crate::{
    application::AppView,
    core::{
        ComponentRuntimeMetrics, HostProjectionMetrics, HostTree, HostTreeBuilder,
        LayoutCommitMetrics, LayoutRuntime, UiRuntime, UiScale, UiTaskSpawner, UiWake,
    },
};

/// Owns the complete retained UI state for one native window.
///
/// A backend may be recreated or switched without replacing this session, so component,
/// input, layout and scene identities survive renderer lifecycle changes.
#[derive(Default)]
pub struct UiSession {
    runtime: UiRuntime,
    host: HostRuntime,
    layout: LayoutRuntime,
    tree: HostTree,
    invalidations: InvalidationSet,
    render_context: Option<(UiRect, UiScale)>,
    component_metrics: ComponentRuntimeMetrics,
    projection_metrics: HostProjectionMetrics,
    #[cfg(feature = "diagnostics-timing")]
    render_timings: SessionRenderTimings,
}

#[cfg(feature = "diagnostics-timing")]
#[derive(Clone, Copy, Debug, Default)]
#[doc(hidden)]
pub struct SessionRenderTimings {
    pub pending_updates_ms: f32,
    pub prepare_render_ms: f32,
    pub retained_snapshot_ms: f32,
    pub declarative_mount_ms: f32,
    pub focus_animation_sync_ms: f32,
    pub focus_sync_ms: f32,
    pub focus_rebuild_ms: f32,
    pub animation_target_sync_ms: f32,
    pub animation_rebuild_ms: f32,
    pub animation_sync_nodes: usize,
    pub focus_sync_needed: bool,
    pub runtime_reconcile_ms: f32,
    pub layout_ms: f32,
    pub host_commit_ms: f32,
    pub total_ms: f32,
}

/// Timings of the mount, focus and animation sync phases of one render.
#[derive(Clone, Copy, Default)]
#[cfg_attr(not(feature = "diagnostics-timing"), allow(dead_code))]
struct SyncTimings {
    declarative_mount_ms: f32,
    focus_sync_ms: f32,
    focus_rebuild_ms: f32,
    animation_target_sync_ms: f32,
    animation_rebuild_ms: f32,
    animation_sync_nodes: usize,
    focus_sync_needed: bool,
}

impl UiSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn runtime(&self) -> &UiRuntime {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut UiRuntime {
        &mut self.runtime
    }

    pub fn invalidations_mut(&mut self) -> &mut InvalidationSet {
        &mut self.invalidations
    }

    pub fn render_tree(&self) -> HostTree {
        self.tree.clone()
    }

    pub fn prepare_render(&mut self, viewport: UiRect, scale: UiScale) {
        self.layout.set_viewport(viewport);
        let context = (viewport, scale);
        if self.render_context != Some(context) {
            // A new size reaches components through what they read of it and through props.
            // Another scale changes how everything measures, so everything runs again.
            match self.render_context {
                Some((_, previous_scale)) if previous_scale == scale => self
                    .runtime
                    .component_tree()
                    .mark_viewport_dependents_dirty(),
                _ => self.runtime.invalidate_all_components(),
            }
            self.render_context = Some(context);
            self.invalidations.invalidate_all();
        }
    }

    /// Repaints everything without running the components again.
    pub fn invalidate_frame(&mut self) {
        self.invalidations.invalidate_all();
    }

    pub fn replace_tree(&mut self, tree: HostTree) {
        self.tree = tree;
    }

    pub fn tree(&self) -> &HostTree {
        &self.tree
    }

    pub fn has_tree(&self) -> bool {
        !self.tree.nodes().is_empty()
    }

    pub fn handle_input(&mut self, input: crate::core::InputEvent) -> crate::core::RuntimeOutput {
        self.runtime.handle_input(&self.tree, input)
    }

    pub fn advance(&mut self, elapsed_ms: f32) -> crate::core::RuntimeOutput {
        self.runtime.advance(&mut self.tree, elapsed_ms)
    }

    pub fn handle_default_action(
        &mut self,
        action: crate::core::UiDefaultAction,
    ) -> crate::core::RuntimeOutput {
        self.runtime.handle_default_action(&self.tree, action)
    }

    /// Runs every handler and default action that one runtime output produced.
    ///
    /// This is [`dispatch_runtime_output`](crate::core::dispatch_runtime_output) with the
    /// session's own default-action handling, for callers that have no use for the
    /// per-handler contexts: tests, and applications that drive a session directly.
    pub fn dispatch_output(
        &mut self,
        output: crate::core::RuntimeOutput,
        application: &crate::application::ApplicationContext,
        window: &crate::window::WindowId,
    ) -> crate::core::RuntimeOutput {
        crate::core::dispatch_runtime_output(
            output,
            application,
            window,
            |action| self.handle_default_action(action),
            |_| {},
        )
    }

    /// Sends one input event through the session and runs everything it triggers.
    pub fn dispatch_input(
        &mut self,
        input: crate::core::InputEvent,
        application: &crate::application::ApplicationContext,
        window: &crate::window::WindowId,
    ) -> crate::core::RuntimeOutput {
        let output = self.handle_input(input);
        self.dispatch_output(output, application, window)
    }

    pub fn commit(&mut self, viewport: UiRect) -> HostCommit {
        self.layout.set_viewport(viewport);
        let changes = self.tree.take_projection_changes();
        let (layout, changes) = self.layout.update_projection(&mut self.tree, changes);
        if layout.laid_out_nodes > 0 {
            self.runtime.reconcile_tree_focus(&self.tree);
        }
        self.host.commit_projection(
            &self.tree,
            &self.runtime.interaction_state(),
            viewport,
            &mut self.invalidations,
            changes,
        )
    }

    /// Mounts `view`, then rebuilds once more when focus or animation targets changed.
    fn mount_synced_tree(
        &mut self,
        retained: HostTree,
        view: &AppView,
        viewport: UiRect,
        scale: UiScale,
    ) -> (HostTree, HostProjectionMetrics, SyncTimings) {
        #[cfg_attr(not(feature = "diagnostics-timing"), allow(unused_mut))]
        let mut timings = SyncTimings::default();
        #[cfg(feature = "diagnostics-timing")]
        let mount_started = Instant::now();
        let (mut tree, mut metrics) =
            self.build_view_tree_from(retained, Arc::clone(view), viewport, scale);
        #[cfg(feature = "diagnostics-timing")]
        {
            timings.declarative_mount_ms = elapsed_ms(mount_started);
            timings.focus_sync_needed = tree.needs_focus_sync();
        }
        #[cfg(feature = "diagnostics-timing")]
        let focus_started = Instant::now();
        let focus_changed = self.runtime.sync_tree_focus(&tree);
        #[cfg(feature = "diagnostics-timing")]
        {
            timings.focus_sync_ms = elapsed_ms(focus_started);
        }
        #[cfg(feature = "diagnostics-timing")]
        let focus_rebuild_started = Instant::now();
        if focus_changed {
            (tree, metrics) = self.build_view_tree_from(tree, Arc::clone(view), viewport, scale);
        }
        #[cfg(feature = "diagnostics-timing")]
        {
            timings.focus_rebuild_ms = elapsed_ms(focus_rebuild_started);
            timings.animation_sync_nodes = tree.animation_sync_ids().count();
        }
        #[cfg(feature = "diagnostics-timing")]
        let animation_started = Instant::now();
        let animation_targets_changed = self.runtime.sync_tree_animation_targets(&tree);
        #[cfg(feature = "diagnostics-timing")]
        {
            timings.animation_target_sync_ms = elapsed_ms(animation_started);
        }
        #[cfg(feature = "diagnostics-timing")]
        let animation_rebuild_started = Instant::now();
        if animation_targets_changed {
            (tree, metrics) = self.build_view_tree_from(tree, Arc::clone(view), viewport, scale);
        }
        #[cfg(feature = "diagnostics-timing")]
        {
            timings.animation_rebuild_ms = elapsed_ms(animation_rebuild_started);
        }
        (tree, metrics, timings)
    }

    pub fn render_view(&mut self, view: &AppView, viewport: UiRect, scale: UiScale) -> HostCommit {
        #[cfg(feature = "diagnostics-timing")]
        let total_started = Instant::now();
        #[cfg(feature = "diagnostics-timing")]
        let pending_updates_started = Instant::now();
        self.apply_pending_updates();
        #[cfg(feature = "diagnostics-timing")]
        let pending_updates_ms = elapsed_ms(pending_updates_started);

        #[cfg(feature = "diagnostics-timing")]
        let prepare_render_started = Instant::now();
        self.prepare_render(viewport, scale);
        #[cfg(feature = "diagnostics-timing")]
        let prepare_render_ms = elapsed_ms(prepare_render_started);

        #[cfg(feature = "diagnostics-timing")]
        let retained_snapshot_started = Instant::now();
        let retained = self.render_tree();
        #[cfg(feature = "diagnostics-timing")]
        let retained_snapshot_ms = elapsed_ms(retained_snapshot_started);

        #[cfg_attr(not(feature = "diagnostics-timing"), allow(unused_variables))]
        let (tree, projection_metrics, sync) =
            self.mount_synced_tree(retained, view, viewport, scale);
        self.component_metrics = self.runtime.component_tree().metrics();
        self.projection_metrics = projection_metrics;
        self.replace_tree(tree);

        #[cfg(feature = "diagnostics-timing")]
        let layout_started = Instant::now();
        let changes = self.tree.take_projection_changes();
        let (layout, changes) = self.layout.update_projection(&mut self.tree, changes);
        if layout.laid_out_nodes > 0 {
            self.runtime.reconcile_tree_focus(&self.tree);
        }
        #[cfg(feature = "diagnostics-timing")]
        let layout_ms = elapsed_ms(layout_started);

        #[cfg(feature = "diagnostics-timing")]
        let host_commit_started = Instant::now();
        let commit = self.host.commit_projection(
            &self.tree,
            &self.runtime.interaction_state(),
            viewport,
            &mut self.invalidations,
            changes,
        );
        #[cfg(feature = "diagnostics-timing")]
        {
            self.render_timings = SessionRenderTimings {
                pending_updates_ms,
                prepare_render_ms,
                retained_snapshot_ms,
                declarative_mount_ms: sync.declarative_mount_ms,
                focus_animation_sync_ms: sync.focus_sync_ms
                    + sync.focus_rebuild_ms
                    + sync.animation_target_sync_ms
                    + sync.animation_rebuild_ms,
                focus_sync_ms: sync.focus_sync_ms,
                focus_rebuild_ms: sync.focus_rebuild_ms,
                animation_target_sync_ms: sync.animation_target_sync_ms,
                animation_rebuild_ms: sync.animation_rebuild_ms,
                animation_sync_nodes: sync.animation_sync_nodes,
                focus_sync_needed: sync.focus_sync_needed,
                runtime_reconcile_ms: 0.0,
                layout_ms,
                host_commit_ms: elapsed_ms(host_commit_started),
                total_ms: elapsed_ms(total_started),
            };
        }
        commit
    }

    fn build_view_tree_from(
        &self,
        retained: HostTree,
        view: AppView,
        viewport: UiRect,
        scale: UiScale,
    ) -> (HostTree, HostProjectionMetrics) {
        let interaction = self.runtime.interaction_state();
        let mut builder = HostTreeBuilder::from_retained(retained);
        builder.mount(
            view,
            viewport,
            crate::core::RenderServices {
                interaction: &interaction,
                animations: self.runtime.animations(),
                component_states: self.runtime.component_states(),
                component_tree: self.runtime.component_tree(),
                contexts: self.runtime.contexts(),
                hook_states: self.runtime.hook_states(),
                hook_updates: self.runtime.hook_updates(),
                task_spawner: self.runtime.task_spawner(),
                effects: self.runtime.effects(),
            },
            scale,
        );
        let metrics = builder.projection_metrics();
        for (node, slot, binding) in builder.take_bindings() {
            self.runtime.register_signal_binding(node, slot, &binding);
        }
        (builder.finish(), metrics)
    }

    pub fn apply_pending_updates(&mut self) -> crate::core::PendingUpdateOutput {
        let mut updates = self.runtime.apply_pending_updates(&self.tree);
        updates
            .dirty_ids
            .extend(self.runtime.apply_signal_patches(&mut self.tree));
        if updates.focus_changed {
            self.invalidate_all();
        }
        updates
    }

    pub fn layout_metrics(&self) -> LayoutCommitMetrics {
        self.layout.metrics()
    }

    pub fn component_metrics(&self) -> ComponentRuntimeMetrics {
        self.component_metrics
    }

    pub fn projection_metrics(&self) -> HostProjectionMetrics {
        self.projection_metrics
    }

    pub(crate) fn memory_usage(&self) -> (crate::memory::CacheUsage, crate::memory::CacheUsage) {
        let component = self.runtime.component_tree().output_memory_usage();
        let host_scene_bytes = self
            .tree
            .estimated_bytes()
            .saturating_add(self.host.estimated_bytes());
        let host_scene = crate::memory::CacheUsage {
            rebuildable_bytes: host_scene_bytes,
            cpu_bytes: host_scene_bytes,
            entries: self
                .tree
                .nodes()
                .len()
                .saturating_add(usize::from(self.has_tree())),
            largest_entry_bytes: self.host.estimated_bytes(),
            ..Default::default()
        };
        (component, host_scene)
    }

    pub(crate) fn trim_component_outputs(&mut self, target_bytes: usize) -> usize {
        let released = self.runtime.component_tree().trim_outputs(target_bytes);
        if released > 0 {
            self.invalidations.invalidate_all();
        }
        released
    }

    pub(crate) fn trim_host_scene(&mut self) -> usize {
        let before = self.memory_usage().1.rebuildable_bytes;
        self.clear_host();
        self.invalidate_all();
        before
    }

    #[cfg(feature = "diagnostics-timing")]
    #[doc(hidden)]
    pub fn render_timings(&self) -> SessionRenderTimings {
        self.render_timings
    }

    pub fn invalidate_all(&mut self) {
        self.runtime.invalidate_all_components();
        self.invalidations.invalidate_all();
    }

    pub fn clear_host(&mut self) {
        self.host.clear();
        self.layout.clear();
        self.tree = HostTree::new();
        self.render_context = None;
        self.invalidations = InvalidationSet::new();
    }

    /// Releases retained drawing data while preserving state, hooks, effects and tasks.
    pub(crate) fn suspend_rendering(&mut self) {
        self.runtime.suspend_rendering();
        self.trim_component_outputs(0);
        self.trim_host_scene();
    }

    pub fn reset(&mut self) {
        self.runtime.reset();
        self.clear_host();
    }

    pub fn set_wake(&self, wake: UiWake) {
        self.runtime.set_wake(wake);
    }

    pub fn set_task_spawner(&mut self, spawner: UiTaskSpawner) {
        self.runtime.set_task_spawner(spawner);
    }
}

#[cfg(feature = "diagnostics-timing")]
fn elapsed_ms(started: Instant) -> f32 {
    started.elapsed().as_secs_f32() * 1_000.0
}

#[cfg(test)]
#[path = "session_test.rs"]
mod tests;
