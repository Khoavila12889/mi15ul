package vn.dashboard.theme;

import android.app.*;
import android.content.*;
import android.content.res.*;
import android.graphics.*;
import android.graphics.drawable.*;
import android.os.*;
import android.provider.Settings;
import android.view.*;
import android.widget.*;
import java.text.SimpleDateFormat;
import java.io.*;
import android.net.Uri;
import android.provider.MediaStore;
import android.content.ContentValues;
import java.util.*;

final class Dashboard {
    private final Main app;
    private final SharedPreferences prefs;
    private final boolean dark;
    private final int accent, accentDark;
    private final int bg, surface, ink, muted, blue, tint, hair;
    private final LinearLayout body;
    private TextView title, detail, access, last, language, check, activity, otaInfo;
    private Switch auto, night;
    private Mark shield;
    private boolean checking;

    Dashboard(Main a){
        app=a;
        prefs=Main.prefs(a);
        String mode=prefs.getString("theme_mode","system");
        boolean sysDark=(a.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)==Configuration.UI_MODE_NIGHT_YES;
        dark="dark".equals(mode)||("system".equals(mode)&&sysDark);
        int[] accents={0xff2456cb,0xff0a7a4b,0xff6d28d9,0xffea580c,0xffe11d48};
        int[] accentsDark={0xff173e99,0xff065f46,0xff4c1d95,0xff9a3412,0xff881337};
        int ai=Math.max(0,Math.min(4,prefs.getInt("theme_accent",0)));
        accent=accents[ai]; accentDark=accentsDark[ai];
        bg=dark?0xff10131b:0xfff3f5fa;
        surface=dark?0xff1c2230:Color.WHITE;
        ink=dark?0xfff2f5ff:0xff17223b;
        muted=dark?0xffbac4da:0xff56637b;
        blue=dark?lighten(accent):accent;
        tint=dark?0xff293953:mix(accent,Color.WHITE,.90f);
        hair=dark?0xff323b4d:0xffe9edf5;
        ScrollView scroll=new ScrollView(app);
        scroll.setBackgroundColor(bg);
        scroll.setVerticalScrollBarEnabled(false);
        scroll.setFillViewport(true);
        app.getWindow().setStatusBarColor(bg);
        app.getWindow().setNavigationBarColor(bg);
        app.getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE |
            View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION |
            (dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR|View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR));
        scroll.setOnApplyWindowInsetsListener((v,w)->{
            int l=w.getSystemWindowInsetLeft(),r=w.getSystemWindowInsetRight();
            int extra=Math.max(0,(v.getWidth()-l-r-dp(570))/2);
            v.setPadding(l+extra,w.getSystemWindowInsetTop(),r+extra,w.getSystemWindowInsetBottom());
            return w;
        });
        body=column();
        pad(body,18,10,18,24);
        scroll.addView(body);
        app.setContentView(scroll);
        LinearLayout head=row();
        add(body,head,0);
        ImageView brand=new ImageView(app);
        brand.setImageResource(app.getApplicationInfo().icon);
        brand.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        head.addView(brand,dp(36),dp(36));
        TextView name=text("Dashboard Việt hóa",21,ink,true);
        pad(name,10,0,0,0);
        weight(head,name);
        Mark help=new Mark(6,muted);
        help.setContentDescription("Hướng dẫn và thông tin ứng dụng");
        tap(help,0,24,v->help());
        head.addView(help,dp(48),dp(48));

        LinearLayout hero=column();
        add(body,hero,14);
        GradientDrawable grad=new GradientDrawable(GradientDrawable.Orientation.TL_BR,
            new int[]{accentDark,accent,accentDark});
        grad.setCornerRadius(dp(24));
        hero.setBackground(grad);
        pad(hero,18,19,18,16);
        LinearLayout summary=row();
        add(hero,summary,0);
        LinearLayout copy=column();
        weight(summary,copy);
        TextView label=text("TRẠNG THÁI MTZVN",12,0xffdeebff,true);
        label.setLetterSpacing(.09f);
        add(copy,label,0);
        title=text("",23,Color.WHITE,true);
        add(copy,title,5);
        shield=new Mark(7,Color.WHITE);
        summary.addView(shield,dp(62),dp(62));
        detail=text("",14,0xffedf4ff,false);
        add(hero,detail,6);
        check=text("Kiểm tra lại",16,accentDark,true);
        check.setGravity(Gravity.CENTER);
        check.setMinHeight(dp(48));
        tap(check,Color.WHITE,15,v->measure());
        add(hero,check,16);

        section("Bảo vệ tiếng Việt");
        LinearLayout safety=card();
        auto=toggle(safety,0,"Tự áp lại MTZVN",prefs.getBoolean("auto",false));
        divider(safety);
        night=toggle(safety,1,"Phục hồi qua đêm",prefs.getBoolean("overnight",false));
        divider(safety);
        access=link(safety,2,"Quyền Trợ năng",v->settings(Settings.ACTION_ACCESSIBILITY_SETTINGS));
        divider(safety);
        link(safety,2,"Mở khoá Trợ năng không cần PC",v->Unlock.run(app,this::refresh));
        auto.setOnCheckedChangeListener((b,on)->{
            prefs.edit().putBoolean("auto",on).apply();
            Main.schedule(app); Retention.sync(app); refresh();
        });
        night.setOnCheckedChangeListener((b,on)->{
            prefs.edit().putBoolean("overnight",on).remove("tries").remove("launch_tries").remove("click_tries").remove("verify_tries").remove("last_failure").apply();
            Main.schedule(app); Retention.sync(app); refresh();
        });
        last=text("",14,muted,false);
        pad(last,5,0,5,0);
        add(body,last,8);
        section("Thao tác nhanh");
        LinearLayout tools=card();
        activity=link(tools,7,"Nhật ký realtime",v->history());
        divider(tools);
        link(tools,3,"Mở Chủ đề "+Rules.PACKS[Guard.selectedIndex(app)],v->app.openTheme());
        divider(tools);
        link(tools,4,"Kiểm tra bản dịch",v->settings(Settings.ACTION_SETTINGS));
        divider(tools);
        language=link(tools,5,"Ngôn ngữ hệ thống",v->settings(Settings.ACTION_LOCALE_SETTINGS));
        section("Chủ đề Việt hoá");
        LinearLayout packs=card();
        String[] packNames=Rules.PACKS;
        String[] packNotes={"Việt hoá sâu · Sáng & Tối","Bản trong APK","Bản đã nhập · Đồng bộ qua ADB"};
        int selPack=Guard.selectedIndex(app);
        for(int i=0;i<packNames.length;i++){
            if(i>0)divider(packs);
            LinearLayout r=item(packs,3);
            LinearLayout g=column();pad(g,12,0,6,0);weight(r,g);
            TextView pn=text(packNames[i],16,ink,true);pn.setSingleLine(true);pn.setEllipsize(android.text.TextUtils.TruncateAt.END);add(g,pn,0);
            TextView pd=text(packNotes[i],13,muted,false);pd.setSingleLine(true);pd.setEllipsize(android.text.TextUtils.TruncateAt.END);add(g,pd,1);
            TextView mark=text(i==selPack?"● Đang chọn":"○ Chọn",13,i==selPack?blue:muted,true);
            r.addView(mark);
            final int idx=i;
            tap(r,0,18,v->{
                if(idx==selPack)return;
                prefs.edit().putInt("theme_pack",idx).remove("time").remove("state").remove("observed")
                    .remove("misses").remove("pending_recovery").remove("pending_since").remove("verify_pending")
                    .remove("manual_check_until").remove("attempt").remove("probe").remove("last").apply();
                app.recreate();});
            r.setContentDescription(packNames[i]+". "+packNotes[i]);
        }
        divider(packs);
        link(packs,3,"Mở / Áp dụng chủ đề đã chọn",v->app.openTheme());
        divider(packs);
        link(packs,4,"Xuất MTZVN 2027.6",v->exportTheme());
        TextView packHint=text("Chọn bản rồi nhấn Mở / Áp dụng. Sau khi nhập, chạy Theo-doi.cmd để đồng bộ ID. Kiểm tra đối chiếu Cài đặt, SystemUI và Thư viện.",13,muted,false);
        pad(packHint,5,0,5,0);add(body,packHint,8);
        section("Cập nhật ứng dụng");
        LinearLayout otaCard=card();
        LinearLayout otaRow=item(otaCard,13);
        LinearLayout og=column();pad(og,12,0,6,0);weight(otaRow,og);
        add(og,text("Kiểm tra bản mới",16,ink,true),0);
        otaInfo=text("Bản đang dùng "+Updater.currentName(app)+" · OTA qua GitHub",13,muted,false);
        otaInfo.setSingleLine(true);otaInfo.setEllipsize(android.text.TextUtils.TruncateAt.END);add(og,otaInfo,1);
        otaRow.addView(new Mark(8,muted),dp(20),dp(28));
        tap(otaRow,0,18,v->Updater.check(app,true,this::otaStatus));
        section("Giao diện");
        LinearLayout themeCard=card();
        LinearLayout modeRow=item(themeCard,11);
        LinearLayout mg=column();pad(mg,12,0,6,0);weight(modeRow,mg);
        add(mg,text("Chế độ hiển thị",16,ink,true),0);
        String[] modeNames={"Theo hệ thống","Sáng","Tối"};
        String[] modeVals={"system","light","dark"};
        int curMode="light".equals(mode)?1:"dark".equals(mode)?2:0;
        TextView modeInfo=text(modeNames[curMode],13,muted,false);add(mg,modeInfo,1);
        modeRow.addView(new Mark(8,muted),dp(20),dp(28));
        tap(modeRow,0,18,v->{
            new AlertDialog.Builder(app,dark?AlertDialog.THEME_DEVICE_DEFAULT_DARK:AlertDialog.THEME_DEVICE_DEFAULT_LIGHT)
              .setTitle("Chế độ hiển thị").setSingleChoiceItems(modeNames,curMode,(d,i)->{
                prefs.edit().putString("theme_mode",modeVals[i]).apply();d.dismiss();app.recreate();
              }).show();
        });
        divider(themeCard);
        LinearLayout accRow=item(themeCard,12);
        LinearLayout ag=column();pad(ag,12,0,6,0);weight(accRow,ag);
        add(ag,text("Màu nhấn",16,ink,true),0);
        String[] accNames={"Xanh dương","Xanh ngọc","Tím","Cam","Hồng"};
        TextView accInfo=text(accNames[ai],13,muted,false);add(ag,accInfo,1);
        LinearLayout dots=row();
        for(int i=0;i<accents.length;i++){
            View dot=new View(app);dot.setBackground(shape(accents[i],99));
            LinearLayout.LayoutParams dl=new LinearLayout.LayoutParams(dp(26),dp(26));dl.leftMargin=dp(6);
            dots.addView(dot,dl);
            final int idx=i;
            dot.setOnClickListener(v->{prefs.edit().putInt("theme_accent",idx).apply();app.recreate();});
            dot.setContentDescription("Màu "+accNames[i]);
        }
        accRow.addView(dots);
        refresh();
    }
    static int lighten(int c){return mix(c,Color.WHITE,.45f);}
    static int mix(int a,int b,float f){
        int r=Math.round(Color.red(a)*(1-f)+Color.red(b)*f);
        int g=Math.round(Color.green(a)*(1-f)+Color.green(b)*f);
        int bl=Math.round(Color.blue(a)*(1-f)+Color.blue(b)*f);
        return Color.rgb(r,g,bl);
    }
    int dp(int value){return Math.round(value*app.getResources().getDisplayMetrics().density);}
    void pad(View v,int l,int t,int r,int b){v.setPadding(dp(l),dp(t),dp(r),dp(b));}
    LinearLayout column(){
        LinearLayout v=new LinearLayout(app);v.setOrientation(LinearLayout.VERTICAL);return v;
    }
    LinearLayout row(){
        LinearLayout v=new LinearLayout(app);v.setGravity(Gravity.CENTER_VERTICAL);return v;
    }
    void add(LinearLayout parent,View v,int top){
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.topMargin=dp(top);parent.addView(v,lp);
    }
    void weight(LinearLayout parent,View v){parent.addView(v,new LinearLayout.LayoutParams(0,-2,1));}
    TextView text(String value,int size,int color,boolean bold){
        TextView t=new TextView(app);
        t.setText(value);t.setTextSize(size);t.setTextColor(color);
        t.setTypeface(Typeface.create(Typeface.SANS_SERIF,bold?600:400,false));
        t.setLineSpacing(0,1.05f);
        return t;
    }
    GradientDrawable shape(int color,int radius){
        GradientDrawable g=new GradientDrawable();g.setColor(color);g.setCornerRadius(dp(radius));return g;
    }
    void tap(View v,int color,int radius,View.OnClickListener click){
        v.setBackground(new RippleDrawable(ColorStateList.valueOf(0x332c73ea),shape(color,radius),shape(Color.WHITE,radius)));
        v.setOnClickListener(click);v.setFocusable(true);
        if(v instanceof TextView) v.setAccessibilityDelegate(new View.AccessibilityDelegate(){
            public void onInitializeAccessibilityNodeInfo(View view,android.view.accessibility.AccessibilityNodeInfo n){
                super.onInitializeAccessibilityNodeInfo(view,n);n.setClassName(Button.class.getName());
            }
        });
    }
    void section(String s){
        TextView h=text(s,17,ink,true);h.setAccessibilityHeading(true);pad(h,4,0,0,0);add(body,h,19);
    }
    LinearLayout card(){
        LinearLayout c=column();c.setBackground(shape(surface,20));add(body,c,9);return c;
    }
    void divider(LinearLayout c){
        View line=new View(app);line.setBackgroundColor(hair);
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,dp(1));lp.leftMargin=dp(64);lp.rightMargin=dp(16);c.addView(line,lp);
    }
    LinearLayout item(LinearLayout c,int icon){
        LinearLayout r=row();r.setMinimumHeight(dp(62));pad(r,14,8,14,8);add(c,r,0);
        Mark m=new Mark(icon,blue);m.setBackground(shape(tint,12));r.addView(m,dp(38),dp(38));
        return r;
    }
    TextView link(LinearLayout c,int icon,String label,View.OnClickListener click){
        LinearLayout r=item(c,icon);
        LinearLayout group=column();pad(group,12,0,6,0);weight(r,group);
        add(group,text(label,16,ink,true),0);
        TextView info=text("",13,muted,false);info.setVisibility(View.GONE);add(group,info,1);
        r.addView(new Mark(8,muted),dp(20),dp(28));tap(r,0,18,click);
        r.setScreenReaderFocusable(true);
        return info;
    }
    Switch toggle(LinearLayout c,int icon,String label,boolean value){
        LinearLayout r=item(c,icon);
        LinearLayout group=column();pad(group,12,0,5,0);weight(r,group);
        add(group,text(label,16,ink,true),0);
        TextView hint=text("",13,muted,false);add(group,hint,1);
        Switch s=new Switch(app);s.setTag(hint);s.setChecked(value);s.setMinHeight(dp(48));s.setMinWidth(dp(48));
        int[][] states={{android.R.attr.state_checked},{}};
        s.setTrackTintList(new ColorStateList(states,new int[]{accent,dark?0xff566277:0xffc3cad9}));
        s.setThumbTintList(ColorStateList.valueOf(Color.WHITE));
        r.addView(s);
        group.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        tap(r,0,18,v->s.performClick());
        r.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        r.setFocusable(false);
        return s;
    }
    void hint(Switch s,String label,String value){
        ((TextView)s.getTag()).setText(value);s.setContentDescription(label+". "+value);
    }
    void settings(String action){
        try{app.startActivity(new Intent(action));}
        catch(ActivityNotFoundException e){Toast.makeText(app,"Không tìm thấy trang cài đặt.",Toast.LENGTH_SHORT).show();}
    }
    void measure(){
        if(checking)return;
        checking=true;check.setText("Đang kiểm tra…");check.setEnabled(false);
        Probe.run(app,()->{
            checking=false;check.setEnabled(true);check.setText("Kiểm tra lại");refresh();
            Toast.makeText(app,prefs.getString("probe","Chạy Theo-doi.cmd để đồng bộ dữ liệu."),Toast.LENGTH_LONG).show();
        });
    }
    void exportTheme(){
        new Thread(()->{
            try{
                Uri uri=null; String where="";
                if(Build.VERSION.SDK_INT>=29){
                    // Xóa bản cũ cùng tên để không sinh MTZVN2027 (1).mtz, (2).mtz…
                    try{app.getContentResolver().delete(MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                        MediaStore.Downloads.DISPLAY_NAME+"=? AND "+MediaStore.Downloads.RELATIVE_PATH+"=?",
                        new String[]{"MTZVN2027.mtz",Environment.DIRECTORY_DOWNLOADS+"/"});}catch(Exception ignored){}
                    ContentValues cv=new ContentValues();
                    cv.put(MediaStore.Downloads.DISPLAY_NAME,"MTZVN2027.mtz");
                    cv.put(MediaStore.Downloads.MIME_TYPE,"application/octet-stream");
                    cv.put(MediaStore.Downloads.RELATIVE_PATH,Environment.DIRECTORY_DOWNLOADS);
                    uri=app.getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI,cv);
                    if(uri==null)throw new IOException("Không tạo được tệp trong Downloads");
                    try(InputStream in=app.getAssets().open("MTZVN2027.mtz");
                        OutputStream out=app.getContentResolver().openOutputStream(uri)){
                        byte[] buf=new byte[65536];int n;while((n=in.read(buf))>0)out.write(buf,0,n);
                    }
                    where="Downloads/MTZVN2027.mtz";
                }else{
                    File f=new File(app.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS),"MTZVN2027.mtz");
                    try(InputStream in=app.getAssets().open("MTZVN2027.mtz");OutputStream out=new FileOutputStream(f)){
                        byte[] buf=new byte[65536];int n;while((n=in.read(buf))>0)out.write(buf,0,n);
                    }
                    where=f.getAbsolutePath();
                }
                final Uri fileUri=uri; final String msg="Đã lưu vào "+where+" trên điện thoại.\n\nNạp file này bằng Dashboard trên PC (Nạp Theme) rồi Áp dụng trong Chủ đề.\n\nKHÔNG dùng Nhập trong Chủ đề: nạp kiểu đó bị coi là theme bên thứ ba, Áp dụng sẽ báo Không thể kết nối mạng.";
                app.runOnUiThread(()->{
                    Toast.makeText(app,"Đã lưu Downloads/MTZVN2027.mtz",Toast.LENGTH_LONG).show();
                    new AlertDialog.Builder(app,dark?AlertDialog.THEME_DEVICE_DEFAULT_DARK:AlertDialog.THEME_DEVICE_DEFAULT_LIGHT)
                        .setTitle("Đã lưu file chủ đề").setMessage(msg)
                        .setPositiveButton("Mở Chủ đề",(d,i)->{
                            // Mở thẳng file bằng app Chủ đề, không qua Share sheet.
                            if(fileUri!=null){
                                try{
                                    app.startActivity(new Intent(Intent.ACTION_VIEW)
                                        .setDataAndType(fileUri,"application/octet-stream")
                                        .setPackage(Main.THEME)
                                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
                                    return;
                                }catch(Exception ignored){}
                            }
                            Intent launch=app.getPackageManager().getLaunchIntentForPackage(Main.THEME);
                            if(launch!=null) app.startActivity(launch);
                            else Toast.makeText(app,"Mở tệp vừa xuất trong Downloads.",Toast.LENGTH_LONG).show();
                        })
                        .setNegativeButton("Đóng",null).show();
                });
            }catch(Exception e){
                app.runOnUiThread(()->Toast.makeText(app,"Không xuất được file chủ đề: "+e.getMessage(),Toast.LENGTH_LONG).show());
            }
        }).start();
    }
    void history(){
        LinearLayout box=new LinearLayout(app);box.setOrientation(LinearLayout.VERTICAL);
        int pad=(int)(16*app.getResources().getDisplayMetrics().density);box.setPadding(pad,pad/2,pad,0);
        TextView status=new TextView(app);status.setTextSize(13);status.setTextColor(muted);box.addView(status);
        ScrollView scroll=new ScrollView(app);
        TextView log=new TextView(app);log.setTextSize(14);log.setTextColor(ink);log.setLineSpacing(0,1.35f);
        scroll.addView(log);box.addView(scroll,new LinearLayout.LayoutParams(-1,(int)(420*app.getResources().getDisplayMetrics().density)));
        AlertDialog.Builder dialog=new AlertDialog.Builder(app,dark?AlertDialog.THEME_DEVICE_DEFAULT_DARK:AlertDialog.THEME_DEVICE_DEFAULT_LIGHT)
            .setTitle("Nhật ký realtime").setView(box).setPositiveButton("Đóng",null);
        if(Retention.enabled(app) && !Retention.running())
            dialog.setNeutralButton("Chạy lại",(d,i)->Retention.sync(app));
        AlertDialog shown=dialog.show();
        Handler handler=new Handler(Looper.getMainLooper());
        Runnable tick=new Runnable(){public void run(){
            if(!shown.isShowing())return;
            Guard.audit(app);
            String now=new SimpleDateFormat("HH:mm:ss · dd/MM/yyyy",Locale.ROOT).format(new Date());
            boolean accessOk=Guard.connected;
            status.setTextColor(accessOk?muted:(dark?0xffffce8e:0xffb3261e));
            status.setText("● LIVE "+now+" · Dịch vụ "+(Retention.running()?"đang chạy":"đã dừng")
                +" · Trợ năng "+(accessOk?"đã kết nối":Guard.enabledInSettings(app)?"⚠ bật nhưng chưa kết nối":"⚠ ĐÃ TẮT/KHOÁ")
                +(accessOk?"":"\n⚠ Không tự phục hồi được. Mở khoá bằng ADB rồi bật lại Trợ năng.")
                +"\nTự làm mới mỗi giây · mới nhất ở trên");
            log.setText(prefs.getString("events","Chưa ghi nhận sự kiện nào.").replace("\n","\n\n"));
            handler.postDelayed(this,1000);
        }};
        tick.run();
    }
    void help(){
        new AlertDialog.Builder(app,dark?AlertDialog.THEME_DEVICE_DEFAULT_DARK:AlertDialog.THEME_DEVICE_DEFAULT_LIGHT)
            .setTitle("Dashboard Việt hóa "+Updater.currentName(app))
            .setMessage("1. Chọn đúng phiên bản, áp dụng trong Chủ đề và đặt tiếng Việt làm ngôn ngữ chính. Chủ đề có thể đổi hình nền và biểu tượng.\n\n2. Bật Tự áp lại MTZVN và cấp quyền Trợ năng cho “Giữ Cài đặt tiếng Việt”. Ứng dụng kiểm tra nhãn khi mở trang chính Cài đặt.\n\n3. Để phục hồi qua đêm, chạy Theo-doi.cmd trên PC rồi bật Phục hồi qua đêm. Sau hai lần báo thiếu tệp, ứng dụng có thể mở Chủ đề khi máy đang được sử dụng hoặc vừa mở khóa. Chạy lại công cụ sau khi khởi động máy.\n\n"+prefs.getString("probe","Đối chiếu 3 tệp theo bản đã chọn."))
            .setPositiveButton("Đã hiểu",null).show();
    }
    void otaStatus(String s){ if(otaInfo!=null) otaInfo.setText(s); }
    void refresh(){
        Guard.audit(app);
        long time=prefs.getLong("time",0),age=System.currentTimeMillis()-time;
        int state=prefs.getInt("state",3);
        boolean stale=time==0 || age<0 || age>660000;
        int observed=prefs.getInt("observed",-1);
        String[] names={"Khớp 3 tệp · "+Rules.PACKS[Guard.selectedIndex(app)],"Thiếu tệp Việt hóa",
            observed<0?"Tệp khác bản đã chọn":"Đang dùng "+Rules.PACKS[observed],"Chưa đủ dữ liệu","Cần đổi ngôn ngữ"};
        title.setText(time==0?"Chưa có dữ liệu":stale?"Cần kiểm tra lại":names[state]);
        shield.kind=stale?7:state==0?9:10;shield.invalidate();
        String stamp=new SimpleDateFormat("HH:mm · dd/MM",Locale.ROOT).format(new Date(time));
        detail.setText(time==0?"Chạy Theo-doi.cmd trên PC để bắt đầu.":
            stale&&prefs.getBoolean("pending_recovery",false)?"Đã xác nhận thiếu tệp · Chờ đo mới sau mở khóa · "+stamp:
            (stale?"Lần cuối · ":prefs.getBoolean("direct",false)?"Trực tiếp · ":"ADB · ")+stamp);
        if(Guard.selectedIndex(app)>0){
            String key="local_"+Guard.selectedIndex(app);
            detail.append(prefs.contains(key)?" · Đã đồng bộ ID":" · Chưa đồng bộ ID");
        }
        boolean enabled=auto.isChecked();
        night.setEnabled(enabled);
        View parent=(View)night.getParent();parent.setEnabled(enabled);parent.setAlpha(enabled?1f:.65f);
        hint(auto,"Tự áp lại MTZVN","Khi Cài đặt hiện tiếng Anh");
        hint(night,"Phục hồi qua đêm",!enabled?"Bật tự áp lại trước":"Theo dõi nền có thông báo");
        activity.setVisibility(View.VISIBLE);
        activity.setText(Retention.status(app));
        access.setVisibility(View.VISIBLE);
        access.setText(Guard.connected?"Đã kết nối · Tự phục hồi được":"Chưa bật · Chỉ theo dõi, không tự phục hồi");
        access.setTextColor(Guard.connected?blue:dark?0xffffce8e:0xff914609);
        language.setVisibility(View.VISIBLE);
        Locale system=Resources.getSystem().getConfiguration().getLocales().get(0);
        language.setText(system.getDisplayName(Locale.forLanguageTag("vi")));
        String msg=prefs.getString("last","");
        last.setText(msg);last.setVisibility(msg.isEmpty()?View.GONE:View.VISIBLE);
    }
    final class Mark extends View {
        int kind,color;
        Mark(int k,int c){super(app);kind=k;color=c;setImportantForAccessibility(k==6?IMPORTANT_FOR_ACCESSIBILITY_YES:IMPORTANT_FOR_ACCESSIBILITY_NO);}
        protected void onDraw(Canvas c){
            super.onDraw(c);
            Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);p.setColor(color);p.setStyle(Paint.Style.STROKE);
            p.setStrokeWidth(1.85f);p.setStrokeCap(Paint.Cap.ROUND);p.setStrokeJoin(Paint.Join.ROUND);
            float scale=Math.min(getWidth(),getHeight())/24f*(kind==6?.53f:kind==8?.83f:kind>=7?.98f:.59f);
            c.translate(getWidth()/2f-12*scale,getHeight()/2f-12*scale);c.scale(scale,scale);
            Path path=new Path();
            switch(kind){
                case 0:c.drawArc(4,4,20,20,35,265,false,p);path.moveTo(14,2);path.lineTo(18,5);path.lineTo(14,8);break;
                case 1:path.moveTo(19.8f,14);path.cubicTo(15,16,8,10,11,4);path.cubicTo(1,5,2,20,12,20);path.quadTo(18,20,19.8f,14);break;
                case 2:c.drawCircle(12,4,2,p);c.drawLine(4,8,20,8,p);c.drawLine(12,8,12,13,p);path.moveTo(7,21);path.lineTo(12,13);path.lineTo(17,21);break;
                case 3:path.moveTo(3,5);path.lineTo(8,3);path.cubicTo(9,7,15,7,16,3);path.lineTo(21,5);path.lineTo(22,10);path.lineTo(18,11);path.lineTo(18,21);path.lineTo(6,21);path.lineTo(6,11);path.lineTo(2,10);path.close();break;
                case 4:c.drawRoundRect(3,4,21,20,3,3,p);path.moveTo(8,12);path.lineTo(11,15);path.lineTo(16,9);break;
                case 5:c.drawCircle(12,12,9,p);c.drawOval(8,3,16,21,p);c.drawLine(3,12,21,12,p);break;
                case 6:c.drawCircle(12,12,9,p);c.drawPoint(12,8,p);c.drawLine(12,12,12,16,p);break;
                case 7:c.drawCircle(12,12,8,p);path.moveTo(12,8);path.lineTo(12,12);path.lineTo(15,14);break;
                case 11:path.moveTo(19.8f,14);path.cubicTo(15,16,8,10,11,4);path.cubicTo(1,5,2,20,12,20);path.quadTo(18,20,19.8f,14);break;
                case 12:c.drawCircle(12,12,9,p);c.drawCircle(8.5f,10,1.1f,p);c.drawCircle(12,7.5f,1.1f,p);c.drawCircle(15.5f,10,1.1f,p);path.moveTo(12,21);path.quadTo(10,17,13,16);path.quadTo(17,15,21,12);break;
                case 8:path.moveTo(9,6);path.lineTo(15,12);path.lineTo(9,18);break;
                case 13:path.moveTo(12,3);path.lineTo(12,15);path.moveTo(7,11);path.lineTo(12,16);path.lineTo(17,11);path.moveTo(4,20);path.lineTo(20,20);break;
                default:
                    p.setStyle(Paint.Style.FILL);p.setColor(0x23ffffff);c.drawCircle(12,12,12,p);
                    p.setColor(0xffe1efff);path.moveTo(12,3);path.lineTo(19,6);path.lineTo(19,11);path.quadTo(19,17,12,21);path.quadTo(5,17,5,11);path.lineTo(5,6);path.close();c.drawPath(path,p);
                    path.reset();p.setStyle(Paint.Style.STROKE);p.setColor(0xff214db4);p.setStrokeWidth(1.45f);
                    if(kind==9){path.moveTo(8.8f,12);path.lineTo(11,14.2f);path.lineTo(15.5f,9.5f);}
                    else if(kind==10){c.drawLine(12,8,12,12,p);c.drawPoint(12,15,p);}
                    else{path.moveTo(12,8);path.lineTo(12,12);path.lineTo(14,13.5f);}
            }
            c.drawPath(path,p);
        }
    }
}
