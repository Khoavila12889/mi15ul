#!/system/bin/sh
dir=/data/local/tmp/vn.dashboard.theme
token=$(cat "$dir/session") || exit 1
root=/sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data
# Resolve each imported package by archive hash, never by newest title.
scan_imports(){
    local_1=none
    local_2=none
    for meta in "$root"/meta/theme/*.mrm; do
        [ -r "$meta" ] || continue
        id=$(basename "$meta" .mrm)
        if grep -q 32d28914853ba45dd8c268ca70eb004acc180d7f "$meta"; then local_1=$id
        elif grep -q e3c59f461feddfa4ed1ce86c35eb522aec1e7a00 "$meta"; then local_2=$id
        fi
    done
}
file=/data/system/theme/com.android.settings
initial=
previous=-1
case "$token" in
    day-*) until_epoch=$(( $(date +%s) + 86400 )) ;;
    *) until_epoch=0 ;;
esac
while [ "$(cat "$dir/session")" = "$token" ]; do
    pm path vn.dashboard.theme | grep -q package: || exit 0
    scan_imports
    sample=none
    state=0
    digest=
    if [ ! -r /data/system/theme ] || [ ! -x /data/system/theme ]; then
        state=3
    elif [ ! -s "$file" ]; then
        state=1
    elif digest=$(sha1sum "$file"); then
        sys=$(sha1sum "${file%/*}/com.android.systemui" 2>/dev/null) || sys=none
        gallery=$(sha1sum "${file%/*}/com.miui.gallery" 2>/dev/null) || gallery=none
        sample="${digest%% *}:${sys%% *}:${gallery%% *}"
        [ -n "$initial" ] || initial=$digest
        [ "$initial" = "$digest" ] || state=2
    else
        state=3
    fi
    if [ "$state" = 0 ]; then
        case "$(settings get system system_locales)" in
            vi|vi-*|vi_*|vi,*) ;;
            *) state=4 ;;
        esac
    fi
    if [ "$state" != "$previous" ]; then
        echo "$(date +%s) $state ${digest%% *}" >> "$dir/events.txt"
        tail -n 100 "$dir/events.txt" > "$dir/events.tmp" && mv "$dir/events.tmp" "$dir/events.txt"
    fi
    if [ "$until_epoch" -gt 0 ]; then
        now=$(date +%s)
        echo "$now $state ${digest%% *} $(settings get system system_locales)" >> "$dir/history-24h.txt"
    fi
    am broadcast --user 0 -n 'vn.dashboard.theme/.Main$Report' --ei state "$state" --es local_1 "$local_1" --es local_2 "$local_2" --es sample "$sample" --es digest "${digest%% *}" || {
        sleep 30
        continue
    }
    echo "$token $state" > "$dir/result"
    if [ "$until_epoch" -gt 0 ] && [ "$now" -ge "$until_epoch" ]; then exit 0; fi
    delay=300
    if [ "$state" = 1 ] && [ "$previous" != 1 ]; then delay=30; fi
    previous=$state
    sleep "$delay"
done
