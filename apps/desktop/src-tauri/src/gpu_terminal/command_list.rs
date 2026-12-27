macro_rules! gpu_terminal_commands {
    ($callback:ident) => {
        $callback! {
            gpu_terminal_prepare,
            gpu_terminal_attach,
            gpu_terminal_set_rect,
            gpu_terminal_compact,
            gpu_terminal_detach,
            gpu_terminal_write,
            gpu_terminal_resize,
            gpu_terminal_set_theme,
            gpu_terminal_set_font,
            gpu_terminal_focus,
            gpu_terminal_mouse,
            gpu_terminal_scroll,
            gpu_terminal_scroll_to_bottom,
            gpu_terminal_selection,
            gpu_terminal_serialize,
            gpu_terminal_turns,
            gpu_terminal_select_turn,
            gpu_terminal_play_lines,
            gpu_terminal_reset,
            gpu_terminal_set_pictures,
            gpu_terminal_paste,
            gpu_terminal_scroll_place,
            gpu_terminal_restore_scroll,
            gpu_terminal_set_reserved_keys,
        }
    };
}

macro_rules! command_names {
    ($($name:ident,)*) => {
        &[$(stringify!($name)),*]
    };
}

pub(crate) const COMMANDS: &[&str] = gpu_terminal_commands!(command_names);
