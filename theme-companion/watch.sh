#!/system/bin/sh
dir=/data/local/tmp/vn.dashboard.theme
token=$(cat "$dir/session") || exit 1
root=/sdcard/Android/data/com.android.thememanager/files/MIUI/theme/.data
id=
for meta in $(ls -t "$root"/meta/theme/*.mrm 2>/dev/null); do
    grep -q MTZVN "$meta" || continue
    id=$(basename "$meta" .mrm)
    break
done
file=/data/system/theme/com.android.settings
initial=
previous=-1
case "$token" in
    day-*) until_epoch=$(( $(date +%s) + 86400 )) ;;
    *) until_epoch=0 ;;
esac
while [ "$(cat "$dir/session")" = "$token" ]; do
    pm path vn.dashboard.theme | grep -q package: || exit 0
    state=0
    digest=
    if [ ! -r /data/system/theme ] || [ ! -x /data/system/theme ]; then
        state=3
    elif [ ! -s "$file" ]; then
        state=1
    elif digest=$(sha1sum "$file"); then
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
    am broadcast --user 0 -n 'vn.dashboard.theme/.Main$Report' --ei state "$state" --es theme "$id" --es digest "${digest%% *}" || {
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
