# Each row names the variable that receives one answer. Keep the last bit at the end
# so a short or long reply cannot silently change which features the host links.
read_plan_features() {
    plan_variables=
    for row in \
        has_accent_color:--has-accent-color \
        has_access_actions:--has-access-actions \
        has_access_sets:--has-access-sets \
        has_ibc:--has-app-sources \
        has_atoms:--has-atom-faces \
        has_atom_press:--has-atom-press \
        has_audio:--has-audio \
        has_backdrop_blur:--has-backdrop-blur \
        has_background_layers:--has-background-layers \
        has_background_playback:--has-background-playback= \
        has_border_patterns:--has-border-patterns \
        has_box_lists:--has-box-lists \
        has_shadows:--has-box-shadows \
        has_bundle_version:--has-bundle-version \
        has_button_value:--has-button-value \
        has_caret_color:--has-caret-color \
        has_catalogs:--has-catalogs \
        has_clipboard:--has-clipboard-writer= \
        has_clock:--has-clock \
        has_choice_keys:--has-choice-keys \
        has_color_scheme:--has-color-scheme \
        has_colour_roles:--has-colour-roles \
        has_composition:--has-composition \
        has_context:--has-context-menus \
        has_date_picker:--has-date-picker \
        has_delivery_refusals:--has-delivery-refusals \
        has_descriptions:--has-descriptions \
        has_dialog_backdrop:--has-dialog-backdrop \
        has_dialogs:--has-dialogs \
        has_dials:--has-dials \
        has_disclosures:--has-disclosures \
        has_display_corner:--has-display-corner \
        has_drag_timelines:--has-drag-timelines \
        has_event_facts:--has-event-facts \
        has_exit_motion:--has-exit-motion \
        has_field_commands:--has-field-commands \
        has_field_decorations:--has-field-decorations \
        has_field_sizing:--has-field-sizing \
        has_set_range_text:--has-set-range-text \
        has_file_drops:--has-file-drops \
        has_file_folders:--has-file-folders \
        has_file_input:--has-file-input \
        has_focus_groups:--has-focus-groups \
        has_focus_pairs:--has-focus-pairs \
        has_focus_stops:--has-focus-stops \
        has_font_typography:--has-font-typography \
        has_fonts:--has-fonts \
        has_frame_counts:--has-frame-counts \
        has_frame_forms:--has-frame-forms \
        has_frame_tabs:--has-frame-tabs \
        has_frames:--has-frames \
        has_full_size_sheets:--has-full-size-sheets \
        has_gradients:--has-gradients \
        has_haptics:--has-haptic-commands \
        has_hint_size:--has-hint-size \
        has_head:--has-head \
        has_hit_slop:--has-hit-slop \
        has_hover_look:--has-hover-look \
        has_hrefs:--has-hrefs \
        has_image_blur:--has-image-blur \
        has_image_fade:--has-image-fade \
        has_image_events:--has-image-events \
        has_image_sizes:--has-image-sizes \
        has_images:--has-images \
        has_inline_controls:--has-inline-controls \
        has_interest:--has-interest \
        has_invokers:--has-invokers \
        has_key_routes:--has-key-routes \
        has_key_shortcuts:--has-key-shortcuts \
        has_keyboard_dismissal:--has-keyboard-dismissal \
        has_animation_start:--has-animation-start \
        has_keyframes:--has-keyframes \
        has_kept_mutations:--has-kept-mutations \
        has_layout_motion:--has-layout-motion \
        has_line_room:--has-line-room \
        has_link_role:--has-link-role \
        has_load_sizes:--has-load-sizes \
        has_pinch:--has-pinch \
        has_list_pins:--has-list-pins \
        has_placement:--has-list-placement \
        has_list_reveals:--has-list-reveals \
        has_list_strip:--has-list-strip \
        has_list_marks:--has-list-marks \
        has_list_transitions:--has-list-transitions \
        has_live_options:--has-live-options \
        has_markdown:--has-markdown \
        has_markdown_field:--has-markdown-field \
        has_media_artwork:--has-media-artwork \
        has_media_seek:--has-media-seek \
        has_motion_results:--has-motion-results \
        has_motion_transaction:--has-motion-transaction \
        has_native_slots:--has-native-slots \
        has_option_groups:--has-option-groups \
        has_option_lines:--has-option-lines \
        has_orientationlock:--has-orientationlock \
        has_own_spinbutton:--has-own-spinbutton \
        has_page:--has-page \
        has_page_keyframes:--has-page-keyframes \
        has_page_scroll:--has-page-scroll \
        has_pan:--has-pan \
        has_paragraphs:--has-paragraphs \
        has_player_events:--has-player-events \
        has_pointer_events:--has-pointer-events \
        has_pointer_facts:--has-pointer-facts \
        has_pointers:--has-pointers \
        has_popover_anchor:--has-popover-anchor \
        has_popovers:--has-popovers \
        has_press_detail:--has-press-detail \
        has_press:--has-press-feedback \
        has_progress:--has-progress \
        has_pull_refresh:--has-pull-refresh \
        has_reduced_motion:--has-reduced-motion \
        has_resize:--has-resize \
        has_restoration_state:--has-restoration-state \
        has_forget:--has-forget \
        has_reveal_results:--has-reveal-results \
        has_root_settings:--has-root-settings \
        has_rounded_clips:--has-rounded-clips \
        has_route_sheets:--has-route-sheets \
        has_route_zoom:--has-route-zoom \
        has_routes:--has-routes \
        has_rtl_strip:--has-rtl-strip \
        has_scene_overflow:--has-scene-overflow \
        has_large_text:--has-large-text \
        has_screen_turn:--has-screen-turn \
        has_scroll_clip:--has-scroll-clip \
        has_scroll_drags:--has-scroll-drags \
        has_scroll_metrics:--has-scroll-metrics \
        has_point_reads:--has-point-reads \
        has_scroll_snap:--has-scroll-snap \
        has_scroll_zoom:--has-scroll-zoom \
        has_select:--has-select \
        has_selection_events:--has-selection-events \
        has_set_scheme:--has-set-scheme \
        has_share:--has-share \
        has_shared_elements:--has-shared-elements \
        has_shared_settings:--has-shared-settings \
        has_sheet_stops:--has-sheet-stops \
        has_show_picker:--has-show-picker \
        has_sizing_titles:--has-sizing-titles \
        has_slider:--has-slider \
        has_snap_changes:--has-snap-changes \
        sound_session:--has-sounds= \
        picture_cache:--has-android-picture-cache= \
        has_source_pictures:--has-source-pictures \
        has_status_bar:--has-status-bar-style \
        has_swipe_rows:--has-swipe-rows \
        has_swipe_toggles:--has-swipe-toggles \
        has_text_box:--has-text-box \
        has_text_decoration:--has-text-decoration \
        has_text_groups:--has-text-groups \
        has_text_language:--has-text-language \
        has_text_line_ink:--has-text-line-ink \
        has_text_selection:--has-text-selection \
        has_tile_reorder:--has-tile-reorder \
        has_time_picker:--has-time-picker \
        has_toggles:--has-toggles \
        has_transforms:--has-transforms \
        has_two_states:--has-two-states \
        has_vectors:--has-vectors \
        has_vertical_input:--has-vertical-input \
        has_video:--has-video \
        has_video_alpha:--has-video-alpha \
        has_video_controls:--has-video-controls \
        has_video_cuts:--has-video-cuts \
        has_video_part:--has-video-part \
        has_video_picture:--has-video-picture \
        has_video_policy:--has-video-policy \
        has_video_poster:--has-video-poster \
        has_video_start:--has-video-start \
        has_visibility:--has-visibility \
        has_wakelock:--has-wakelock \
        has_window_requests:--has-window-requests \
        has_wall_clock:--has-wall-clock \
        material_sp:--material-sp \
        has_tier2:--tier2-text
    do
        plan_variables="$plan_variables ${row%%:*}"
        query=${row#*:}
        case $query in
            *=) query="$query$app_dir/app.json" ;;
        esac
        set -- "$@" "$query"
    done
    plan_answers "$@" "$stage/assets/app.plan" > "$stage/plan-flags"
    # Only the variable names above split into words. The answers stay data.
    {
        read -r $plan_variables
        case $has_tier2 in
            0|1) ;;
            *) echo "Expected one answer per plan query and a final text shaping bit." >&2; exit 1 ;;
        esac
        if read -r extra || [ -n "$extra" ]; then
            echo "Expected one line of plan answers." >&2
            exit 1
        fi
    } < "$stage/plan-flags"
}

read_plan_features
export EXACT_ANDROID_PICTURE_CACHE="$picture_cache"
picture_recipe=
if [ "$picture_cache" != 0 ]; then picture_recipe=":pictures=$picture_cache"; fi
has_field_toolbar=$has_markdown_field
if [ "$has_set_range_text" = 1 ]; then has_field_toolbar=1; fi
# A kept request is sent again and settled by the clock.
if [ "$has_kept_mutations" = 1 ]; then has_clock=1; fi
# The paragraph's measurer takes the language of a plain text too.
if [ "$has_text_language" = 1 ]; then has_paragraphs=1; fi
# A font file in the app counts, whether or not a style names its family.
if [ "$has_fonts" != "1" ] && [ -d "$app_dir/assets/fonts" ] && [ ! -L "$app_dir/assets/fonts" ]; then
    if find "$app_dir/assets/fonts" -maxdepth 4 -type f \( -iname '*.ttf' -o -iname '*.otf' \) -print -quit 2>/dev/null | grep -q .; then
        has_fonts="1"
    fi
fi
