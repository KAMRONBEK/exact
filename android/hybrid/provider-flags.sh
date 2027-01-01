# Reads what `stage-native-views` reported about the app and its installed modules into the
# variables of `build.sh`, which sources this file.

provider_flag() {
    value=$(sed -n "s/^$1=//p" "$stage/providers.meta")
    case "$value" in
        0|1) echo "$value" ;;
        *) echo "Update exact-android-tool to report $1 as 0 or 1." >&2; exit 1 ;;
    esac
}
has_inputs=$(provider_flag single_line_inputs)
has_keyboard=$(provider_flag keyboard)
has_image_data=$(provider_flag image_data)
for name in child_order material_backdrop text_root tap_positions gestures bound_shapes \
    bound_dashes bound_outlines vector_loops field_length viewport_scheme shared_streams lossless_changes \
    has_data_actor
do
    eval "$name=\$(provider_flag $name)"
done
if [ "$has_data_actor" = 1 ]; then
    if [ "$installed" = 1 ]; then
        echo "Build an Android dataActor from a source checkout or remove dataActor from app.json." >&2
        exit 1
    fi
    actor_modules=$(provider_flag actor_modules)
    EXACT_ANDROID_ACTOR=$(sed -n 's/^actor_sources=//p' "$stage/providers.meta")
    : "${EXACT_ANDROID_ACTOR:?Update exact-android-tool to report the retained sources}"
    export EXACT_ANDROID_ACTOR
    # The APK binds these names, so a development host cannot be reused across apps.
    all_features=0
fi
api_level=$(sed -n 's/^min_sdk=//p' "$stage/providers.meta")
: "${api_level:?Update exact-android-tool to report the app minimum API}"

# A world and an app surface use the same canvas binding. Only app surfaces take text.
surface_features=""
has_world_models=0
world_model_host=WorldModelsStub.kt
world_model_cfg=""
if [ -n "$drawn" ]; then
    shell_dir="$root/android/shell/java/dev/exact/shell"
    printf '%s\0' "$shell_dir/ExactWorldSurface.java" "$shell_dir/ExactWorldGlyphs.java" "$shell_dir/ExactShake.java" > "$stage/java-sources.list"
    if [ -n "$world_game" ] && grep -qx 'world_models=1' "$stage/world-table.meta"; then
        has_world_models=1
        world_model_host=WorldModels.kt
        world_model_cfg=" --cfg exact_world_models"
        models_dir="$root/android/shell/models/dev/exact/shell"
        printf '%s\0' "$models_dir/WorldModels.java" "$models_dir/ModelDownloads.java" >> "$stage/java-sources.list"
    fi
    if [ "$has_surfaces" = 1 ]; then
        tap_positions=1
        printf '%s\0' "$shell_dir/ExactAppSurface.java" >> "$stage/java-sources.list"
        surface_keyboard=SurfaceKeyboardStub.kt
        editor=$(provider_flag surface_keyboard)
        if [ "$editor" = 1 ]; then
            has_keyboard=1
            surface_features="--features exact-game-android/surface-ime"
            surface_keyboard=SurfaceKeyboard.kt
            printf '%s\0' "$shell_dir/ExactSurfaceText.java" >> "$stage/java-sources.list"
        fi
    fi
fi
