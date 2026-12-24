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
import java.util.*;

final class Dashboard {
    private final Main app;
    private final SharedPreferences prefs;
    private final boolean dark;
    private final int bg, surface, ink, muted, blue, tint, hair;
    private final LinearLayout body;
    private TextView title, detail, access, last, language, check, activity;
    private Switch auto, night;
    private Mark shield;
    private boolean checking;

    Dashboard(Main a){
        app=a;
        prefs=Main.prefs(a);
        dark=(a.getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK)==Configuration.UI_MODE_NIGHT_YES;
        bg=dark?0xff10131b:0xfff3f5fa;
        surface=dark?0xff1c2230:Color.WHITE;
        ink=dark?0xfff2f5ff:0xff17223b;
        muted=dark?0xffbac4da:0xff56637b;
        blue=dark?0xffa9caff:0xff2456cb;
        tint=dark?0xff293953:0xffedf3ff;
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
            new int[]{0xff173e99,0xff255bcc,0xff3145b3});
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
        check=text("Kiểm tra lại",16,0xff1e48b0,true);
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
        auto.setOnCheckedChangeListener((b,on)->{
            prefs.edit().putBoolean("auto",on).apply();
            Main.schedule(app); Retention.sync(app); refresh();
        });
        night.setOnCheckedChangeListener((b,on)->{
            prefs.edit().putBoolean("overnight",on).remove("tries").apply();
            Main.schedule(app); Retention.sync(app); refresh();
        });
        last=text("",14,muted,false);
        pad(last,5,0,5,0);
        add(body,last,8);
        section("Thao tác nhanh");
        LinearLayout tools=card();
        activity=link(tools,7,"Nhật ký bảo vệ",v->history());
        divider(tools);
        link(tools,3,"Mở Chủ đề MTZVN",v->app.openTheme());
        divider(tools);
        link(tools,4,"Kiểm tra bản dịch",v->settings(Settings.ACTION_SETTINGS));
        divider(tools);
        language=link(tools,5,"Ngôn ngữ hệ thống",v->settings(Settings.ACTION_LOCALE_SETTINGS));
        refresh();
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
        s.setTrackTintList(new ColorStateList(states,new int[]{dark?0xff6598ff:0xff3769db,dark?0xff566277:0xffa2acc0}));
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
            Toast.makeText(app,prefs.getString("probe","Chạy Theo-doi.cmd trên PC để lấy mẫu MTZVN."),Toast.LENGTH_LONG).show();
        });
    }
    void history(){
        String message=prefs.getString("events","Chưa ghi nhận sự kiện nào.").replace("\n","\n\n");
        AlertDialog.Builder dialog=new AlertDialog.Builder(app,dark?AlertDialog.THEME_DEVICE_DEFAULT_DARK:AlertDialog.THEME_DEVICE_DEFAULT_LIGHT)
            .setTitle("Nhật ký bảo vệ").setMessage(message).setPositiveButton("Đóng",null);
        if(Retention.enabled(app) && !Retention.running())
            dialog.setNeutralButton("Chạy lại",(d,i)->Retention.sync(app));
        dialog.show();
    }
    void help(){
        new AlertDialog.Builder(app,dark?AlertDialog.THEME_DEVICE_DEFAULT_DARK:AlertDialog.THEME_DEVICE_DEFAULT_LIGHT)
            .setTitle("Dashboard Việt hóa 1.5")
            .setMessage("1. Áp MTZVN bản thường và đặt tiếng Việt làm ngôn ngữ chính. Chủ đề có thể đổi hình nền và biểu tượng.\n\n2. Bật Tự áp lại MTZVN và cấp quyền Trợ năng cho “Giữ Cài đặt tiếng Việt”. Ứng dụng kiểm tra nhãn khi mở trang chính Cài đặt.\n\n3. Để phục hồi qua đêm, chạy Theo-doi.cmd trên PC rồi bật Phục hồi qua đêm. Sau hai lần báo thiếu tệp, ứng dụng có thể mở Chủ đề khi máy đang được sử dụng hoặc vừa mở khóa. Chạy lại công cụ sau khi khởi động máy.\n\n"+prefs.getString("probe","Chưa có mẫu đối chiếu."))
            .setPositiveButton("Đã hiểu",null).show();
    }
    void refresh(){
        long time=prefs.getLong("time",0),age=System.currentTimeMillis()-time;
        int state=prefs.getInt("state",3);
        boolean stale=time==0 || age<0 || age>660000;
        String[] names={"Đã có tệp Việt hóa","Thiếu tệp Việt hóa","Tệp đã thay đổi","Không đọc được tệp","Cần đổi ngôn ngữ"};
        title.setText(time==0?"Chưa có dữ liệu":stale?"Cần kiểm tra lại":names[state]);
        shield.kind=stale?7:state==0?9:10;shield.invalidate();
        String stamp=new SimpleDateFormat("HH:mm · dd/MM",Locale.ROOT).format(new Date(time));
        detail.setText(time==0?"Chạy Theo-doi.cmd trên PC để bắt đầu.":(stale?"Lần cuối · ":prefs.getBoolean("direct",false)?"Trực tiếp · ":"ADB · ")+stamp);
        boolean enabled=auto.isChecked();
        night.setEnabled(enabled);
        View parent=(View)night.getParent();parent.setEnabled(enabled);parent.setAlpha(enabled?1f:.65f);
        hint(auto,"Tự áp lại MTZVN","Khi Cài đặt hiện tiếng Anh");
        hint(night,"Phục hồi qua đêm",!enabled?"Bật tự áp lại trước":"Theo dõi nền có thông báo");
        activity.setVisibility(View.VISIBLE);
        activity.setText(Retention.status(app));
        access.setVisibility(View.VISIBLE);
        access.setText(Guard.connected?"Đã kết nối":"Chạm để cấp quyền");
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
                case 8:path.moveTo(9,6);path.lineTo(15,12);path.lineTo(9,18);break;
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
