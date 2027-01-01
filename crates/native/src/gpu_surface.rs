mod host;
pub use gpu_terminal_host::mac_keys::ReservedKeys;
pub use host::{
    CursorRect, GpuSurfaceHost, InputSink, KeyEvent, KeyModifiers, PointerButton, PointerEvent,
    PointerKind, Rgba, ScrollEvent, SurfaceError, SurfaceInputEvent, SurfaceMetrics, SurfaceRect,
    ThemePalette, attach_webview_surface_with_wgpu, copy_to_clipboard, detach_webview_surface,
    recreate_webview_wgpu_surface, resync_webview_window_surfaces, set_webview_surface_background,
    set_webview_surface_cursor, set_webview_surface_focus, set_webview_surface_rect,
    set_webview_surface_reserved_keys, wgpu_instance,
};

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) fn run() {
        let mut tests: Vec<(&str, fn())> = vec![
            (
                "gt3_gt4_host_geometry_and_entrypoints",
                super::host::gt3_gt4_host_geometry_and_entrypoints,
            ),
            (
                "gt37_every_reserved_shortcut_names_a_key_the_surface_can_name",
                super::host::gt37_every_reserved_shortcut_names_a_key_the_surface_can_name,
            ),
            (
                "gt37_a_key_and_its_repeats_and_release_go_to_one_owner",
                super::host::tests::keys::gt37_a_key_and_its_repeats_and_release_go_to_one_owner,
            ),
        ];
        #[cfg(target_os = "macos")]
        tests.extend([
            (
                "gt3_coordinate_flip_and_drawable_size_are_exact",
                super::host::tests::p2_coordinate_flip_and_drawable_size_are_exact as fn(),
            ),
            (
                "gt3_surface_composites_below_webview_and_above_vibrancy",
                super::host::tests::p2_surface_composites_below_webview_and_above_vibrancy,
            ),
            (
                "gt3_zero_rect_opaque_and_zorder_recovery",
                super::host::tests::gt3_zero_rect_opaque_and_zorder_recovery,
            ),
            (
                "gt3_webview_origin_window_resize_and_backing_scale_resync",
                super::host::tests::gt3_webview_origin_window_resize_and_backing_scale_resync,
            ),
            (
                "gt3_window_focus_resync_keeps_an_opaque_terminal_layer_opaque",
                super::host::opacity_tests::gt3_window_focus_resync_keeps_an_opaque_terminal_layer_opaque,
            ),
            (
                "fp11555f_a_released_gpu_terminal_keeps_no_surface_of_its_size",
                super::host::release_tests::fp11555f_a_released_gpu_terminal_keeps_no_surface_of_its_size,
            ),
            (
                "gt66_a_closed_gpu_terminal_keeps_no_layer",
                super::host::release_tests::gt66_a_closed_gpu_terminal_keeps_no_layer,
            ),
            (
                "gt66_closed_gpu_terminals_give_back_their_memory",
                super::host::release_tests::gt66_closed_gpu_terminals_give_back_their_memory,
            ),
            (
                "gt3a_window_resync_scopes_to_target_window_and_preserves_hidden_surfaces",
                super::host::tests::gt3a_window_resync_scopes_to_target_window_and_preserves_hidden_surfaces,
            ),
            (
                "gt4_keys_reach_the_sink_and_app_chords_yield_to_the_webview",
                super::host::tests::gt4_keys_reach_the_sink_and_app_chords_yield_to_the_webview,
            ),
            (
                "gt4a_dead_key_marks_then_commits_the_accented_character_once",
                super::host::tests::keys::gt4a_dead_key_marks_then_commits_the_accented_character_once,
            ),
            (
                "gt4d_pinyin_marked_text_streams_as_preedit_and_commit_clears_it",
                super::host::tests::ime::gt4d_pinyin_marked_text_streams_as_preedit_and_commit_clears_it,
            ),
            (
                "gt4b_cmd_f_equals_and_zero_reach_the_webview_as_one_app_chord_each",
                super::host::tests::keys::gt4b_cmd_f_equals_and_zero_reach_the_webview_as_one_app_chord_each,
            ),
            (
                "gt4_ime_marked_text_cursor_rect_and_focus_handoff",
                super::host::tests::p2_ime_marked_text_cursor_rect_and_focus_handoff,
            ),
            (
                "gt4_set_focused_false_restores_webview_first_responder_and_stops_key_capture",
                super::host::focus_tests::gt4_set_focused_false_restores_webview_first_responder_and_stops_key_capture,
            ),
            (
                "gt4_restore_webview_focus_preserves_sibling_surface_and_native_editor",
                super::host::focus_tests::gt4_restore_webview_focus_preserves_sibling_surface_and_native_editor,
            ),
            (
                "gt4_restore_webview_focus_recovers_orphaned_window_first_responder",
                super::host::focus_tests::gt4_restore_webview_focus_recovers_orphaned_window_first_responder,
            ),
            (
                "gt4_restore_webview_focus_falls_back_to_wkwebview_in_content_view",
                super::host::focus_tests::gt4_restore_webview_focus_falls_back_to_wkwebview_in_content_view,
            ),
            (
                "gt11_gt19_cursor_rect_updates_off_main_thread_without_blocking",
                super::host::tests::ime::gt11_gt19_cursor_rect_updates_off_main_thread_without_blocking,
            ),
            (
                "u418_a_pasteboard_png_is_kept_and_a_tiff_becomes_png",
                super::host::paste_tests::u418_a_pasteboard_png_is_kept_and_a_tiff_becomes_png,
            ),
            (
                "u7659a_a_pasteboard_file_url_yields_its_path",
                super::host::paste_tests::u7659a_a_pasteboard_file_url_yields_its_path,
            ),
        ]);
        let args: Vec<_> = std::env::args().collect();
        if args.iter().any(|arg| arg == "--list") {
            if !args.iter().any(|arg| arg == "--ignored") {
                for (name, _) in &tests {
                    println!("{name}: test");
                }
            }
            return;
        }
        let named = args
            .iter()
            .any(|arg| tests.iter().any(|(name, _)| arg == name));
        for (name, test) in &tests {
            if !named || args.iter().any(|arg| arg == name) {
                test();
                println!("test {name} ... ok");
            }
        }
    }
}
