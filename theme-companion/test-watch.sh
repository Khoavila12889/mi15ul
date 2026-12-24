#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
sed -e 's|/data/local/tmp/vn.dashboard.theme|monitor|g' -e 's|/data/system/theme|theme|g' -e 's|^root=.*|root=resources|' -e 's/sleep "$delay"/step_once/' watch.sh > "$work/test.sh"
cd "$work"
mkdir -p theme monitor resources/meta/theme
echo test > monitor/session
echo one > theme/com.android.settings
echo ui > theme/com.android.systemui
echo gallery > theme/com.miui.gallery
echo 32d28914853ba45dd8c268ca70eb004acc180d7f > resources/meta/theme/latest.mrm
echo e3c59f461feddfa4ed1ce86c35eb522aec1e7a00 > resources/meta/theme/example.mrm
step=0
lang=vi-VN
pm(){ echo package:ok; }
am(){
    if [ "$step" = 0 ]; then
        test "$local_1" = latest
        test "$sample" = "$(sha1sum theme/com.android.settings | cut -d" " -f1):$(sha1sum theme/com.android.systemui | cut -d" " -f1):$(sha1sum theme/com.miui.gallery | cut -d" " -f1)"
    else
        test "$local_1" = none
    fi
    echo "$state $local_2" >> reports
}
settings(){ echo "$lang"; }
step_once(){
    echo "$delay" >> delays
    case $step in
        0) rm resources/meta/theme/latest.mrm; echo two > "$file" ;;
        1) mv "$file" backup ;;
        2) mv backup "$file"; echo one > "$file"; lang=en-US ;;
        3) mv theme absent ;;
        4) echo end > monitor/session ;;
    esac
    step=$((step+1))
}
source test.sh
diff -u <(printf '%s\n' 300 300 30 300 300) delays
diff -u <(printf '%s example\n' 0 2 1 4 3) reports
echo "5 monitor states passed"
