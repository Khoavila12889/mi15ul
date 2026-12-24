package vn.dashboard.theme;

import android.app.*;
import android.content.*;
import android.net.Uri;
import android.os.*;
import android.widget.*;

public class Main extends Activity {
    static final String THEME = "com.android.thememanager";
    static final String CHANNEL = "theme";
    static SharedPreferences prefs(Context c) {
        SharedPreferences p=c.getSharedPreferences("monitor", MODE_PRIVATE);
        if(!p.contains("sample_schema")){
            p.edit().putInt("sample_schema",1).remove("time").remove("state").remove("baseline")
                .remove("id").remove("probe").remove("misses").remove("pending_recovery")
                .remove("pending_since").remove("verify_pending").remove("last").apply();
        }
        return p;
    }
    static void alert(Context c, String message) {
        NotificationManager nm = c.getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL,"Theo dõi Việt hóa",NotificationManager.IMPORTANCE_DEFAULT));
        if (!nm.areNotificationsEnabled()) return;
        PendingIntent open = PendingIntent.getActivity(c,0,new Intent(c,Main.class),PendingIntent.FLAG_IMMUTABLE);
        nm.notify(7,new Notification.Builder(c,CHANNEL).setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle("Dashboard Việt hóa").setContentText(message)
            .setStyle(new Notification.BigTextStyle().bigText(message)).setContentIntent(open).setAutoCancel(true).build());
    }
    static void schedule(Context c){
        AlarmManager alarms=c.getSystemService(AlarmManager.class);
        PendingIntent tick=PendingIntent.getBroadcast(c,12,new Intent(c,Watch.class),PendingIntent.FLAG_IMMUTABLE);
        SharedPreferences p=prefs(c);
        if(p.getBoolean("auto",false) && p.getBoolean("overnight",false))
            alarms.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP,
                SystemClock.elapsedRealtime()+1800000L,tick);
        else alarms.cancel(tick);
    }
    static void scheduleRecovery(Context c){
        SharedPreferences p=prefs(c);
        if(!Rules.lifecycleRecover(p.getBoolean("auto",false),p.getBoolean("overnight",false))) return;
        AlarmManager alarms=c.getSystemService(AlarmManager.class);
        long[] delays=Rules.lifecycleDelays();
        for(int i=0;i<delays.length;i++){
            PendingIntent recover=PendingIntent.getBroadcast(c,21+i,new Intent(c,Recover.class),
                PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
            alarms.setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP,
                SystemClock.elapsedRealtime()+delays[i],recover);
        }
        Retention.event(c,"Đã hẹn phục hồi dịch vụ 2/4/7 giây");
    }
    public static class Recover extends BroadcastReceiver {
        public void onReceive(Context c,Intent intent){
            SharedPreferences p=prefs(c);
            if(!Rules.lifecycleRecover(p.getBoolean("auto",false),p.getBoolean("overnight",false))) return;
            Retention.sync(c); schedule(c);
            PendingResult result=goAsync();
            Probe.run(c,()->{try{check(c);}finally{result.finish();}});
        }
    }
    static void check(Context c){
        SharedPreferences p=prefs(c);
        if(!p.getBoolean("auto",false) || !p.getBoolean("overnight",false)) return;
        if(!Guard.connected && !p.getBoolean("disconnected",false)){
            alert(c,"Trợ năng chưa kết nối. Mở Dashboard để kiểm tra quyền giữ tiếng Việt.");
            p.edit().putBoolean("disconnected",true).apply();
        }
        if(!Rules.fresh(System.currentTimeMillis()-p.getLong("time",0))){
            if(!p.getBoolean("warned",false)){
                Retention.event(c,"Chưa nhận được kết quả mới");
                alert(c,"Chưa có dữ liệu mới. Kiểm tra bộ theo dõi trên PC.");
                p.edit().putBoolean("warned",true).apply();
            }
        }else Guard.recover();
    }
    public static class InstallResult extends BroadcastReceiver {
        public void onReceive(Context c,Intent i){ Updater.onInstallResult(c,i); }
    }
    public static class Watch extends BroadcastReceiver {
        public void onReceive(Context c,Intent intent){
            schedule(c);
            if(!Retention.enabled(c)) return;
            if(!Retention.running()) alert(c,"Theo dõi nền đã dừng. Mở Dashboard để khởi động lại.");
            PendingResult result=goAsync();
            Probe.run(c,()->{try{check(c);}finally{result.finish();}});
        }
    }
    public static class Boot extends BroadcastReceiver {
        public void onReceive(Context c, Intent i) {
            if(Intent.ACTION_BOOT_COMPLETED.equals(i.getAction()))
                prefs(c).edit().remove("time").remove("warned").remove("disconnected").apply(); // pending/misses survive; fresh measurement still required
            schedule(c);
            if(prefs(c).getBoolean("auto",false) && prefs(c).getBoolean("overnight",false)){
                Retention.sync(c);
                return;
            }
            if (!prefs(c).getBoolean("auto",false)) alert(c,"Máy vừa khởi động. Mở Dashboard để kiểm tra theme.");
        }
    }
    public static class Report extends BroadcastReceiver {
        public void onReceive(Context c, Intent i) {
            int state = i.getIntExtra("state",-1);
            if (state < 0 || state >= labels.length) return;
            SharedPreferences.Editor edit=prefs(c).edit();
            for(int pack=1;pack<=2;pack++){
                String id=i.getStringExtra("local_"+pack);
                if(id==null) continue;
                if(id.matches("[a-fA-F0-9]{8}(-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}"))
                    edit.putString("local_"+pack,id);
                else edit.remove("local_"+pack);
            }
            edit.apply();
            record(c,state,i.getStringExtra("sample"),false);
        }
        static void record(Context c,int state,String sample,boolean direct){
            SharedPreferences p=prefs(c);
            if(state==0 || state==2 || state==4){
                int verified=Rules.verify(Guard.selectedIndex(c),sample);
                if(state!=4 || verified!=0) state=verified;
            }
            if(state==3 && p.getBoolean("direct",false) && Rules.fresh(System.currentTimeMillis()-p.getLong("time",0))) return;
            boolean changed=p.getInt("state",-1)!=state || !p.contains("time");
            SharedPreferences.Editor e = p.edit().putInt("state",state).putLong("time",System.currentTimeMillis());
            e.putBoolean("direct",direct);
            e.putInt("observed",Rules.identify(sample)).remove("baseline").remove("id");
            long now=System.currentTimeMillis();
            int misses=Rules.misses(state,p.getInt("misses",0),now-p.getLong("time",0));
            e.putInt("misses",misses).remove("warned");
            if(state==1 && misses>=2) e.putBoolean("pending_recovery",true).putLong("pending_since",p.getLong("pending_since",now));
            if(state!=1) e.remove("pending_recovery").remove("pending_since");
            if(p.getBoolean("verify_pending",false) && now-p.getLong("clicked_at",0)>=15000){
                e.remove("verify_pending");
                if(state==1 || state==2){
                    e.putInt("verify_tries",p.getInt("verify_tries",0)+1).putLong("last_failure",now)
                     .putString("last","Lỗi xác minh: tài nguyên chưa khớp bản đã chọn. Sẽ thử lại có giới hạn.");
                }
            }

            if(state==0){
                if(p.getInt("misses",0)>0) e.putString("last","Tệp đã trở lại. Mở Cài đặt để kiểm tra bản dịch.");
                e.remove("tries").remove("launch_tries").remove("click_tries").remove("verify_tries").remove("verify_pending").remove("last_failure");
            }
            e.apply();
            if(changed) Retention.event(c,labels[state]+(direct?" · Trực tiếp":" · ADB"));
            Retention.update();
            if(state==1){
                Guard.recover();
                if(direct && misses==1 && Guard.connected && p.getBoolean("auto",false) && p.getBoolean("overnight",false))
                    Probe.confirm(c);
            }
            if (state==0){
                if(!Retention.enabled(c) || (Retention.running() && Guard.connected))
                    c.getSystemService(NotificationManager.class).cancel(7);
            }else if (changed) alert(c,labels[state]);
        }
    }
    static final String[] labels = {"Khớp 3 tệp của bản đã chọn","Thiếu tệp Việt hóa Cài đặt","Tài nguyên khác bản đã chọn","Chưa đủ dữ liệu đối chiếu","Tiếng Việt không còn là ngôn ngữ chính"};
    Dashboard dashboard;
    void openTheme() {
        if(Guard.selectedId(this).isEmpty()){
            Toast.makeText(this,"Chạy Theo-doi.cmd để tìm ID của MTZVN 2027.3 đã nhập.",Toast.LENGTH_LONG).show();
            return;
        }
        Guard.expectManual(this); // Guard canh: đúng bản đã chọn, bắt Can't load/chưa nạp
        String id=Guard.selectedId(this);
        if (!id.isEmpty()) for(String suffix:new String[]{".module.detail.view.ThemeDetailActivity",".activity.ThemeDetailActivity"}) {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse("ViewLocalResource://view.local.resource#"+id))
                    .setClassName(THEME,THEME+suffix).putExtra("REQUEST_RESOURCE_CODE","theme").putExtra("REQUEST_SOURCE_TYPE",1).putExtra("REQUEST_APPLY_EVENT",true));
                return;
            } catch(ActivityNotFoundException | SecurityException ignored) {}
        }
        Intent launch=getPackageManager().getLaunchIntentForPackage(THEME);
        if(launch!=null) startActivity(launch);
        else Toast.makeText(this,"Hãy mở lại ứng dụng Chủ đề trong Dashboard trên PC.",Toast.LENGTH_LONG).show();
    }
    public void onCreate(Bundle b) {
        super.onCreate(b);
        dashboard=new Dashboard(this);
        handleThemeMissing(getIntent());
        if(Build.VERSION.SDK_INT>=33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=0)
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},1);
    }
    protected void onNewIntent(Intent i){super.onNewIntent(i);setIntent(i);handleThemeMissing(i);}
    void handleThemeMissing(Intent i){
        if(i==null) return;
        String name=i.getStringExtra("theme_missing");
        if(name==null) return;
        i.removeExtra("theme_missing");
        if(Guard.selectedIndex(this)==2){
            new AlertDialog.Builder(this).setTitle("Chưa mở được MTZVN 2027.3")
                .setMessage("Kiểm tra bản 2027.3 trong Chủ đề rồi chạy Theo-doi.cmd để cập nhật ID. APK chỉ xuất bản 2027.4.")
                .setPositiveButton("Đóng",null).show();
            return;
        }
        new AlertDialog.Builder(this)
            .setTitle(name+" chưa nạp vào Chủ đề")
            .setMessage("Chủ đề chưa có "+name+" nên không mở/áp dụng được (Can't load resource).\n\n"
                +"Cách nạp: bấm Xuất file MTZVN2027.mtz, file lưu vào Downloads, mở file đó bằng ứng dụng Chủ đề rồi Áp dụng. "
                +"Hoặc nạp bằng Dashboard PC.\n\nSau khi nhập, chạy Theo-doi.cmd để đồng bộ ID trước khi mở lại.")
            .setPositiveButton("Xuất file MTZVN2027.mtz",(d,x)->dashboard.exportTheme())
            .setNegativeButton("Đóng",null).show();
    }
    final Handler handler=new Handler(Looper.getMainLooper());
    final Runnable tick=new Runnable(){public void run(){dashboard.refresh();handler.postDelayed(this,5000);}};
    protected void onResume(){super.onResume();Retention.sync(this);tick.run();Probe.run(this,dashboard::refresh);Updater.check(this,false,dashboard::otaStatus);}
    protected void onPause(){handler.removeCallbacks(tick);super.onPause();}
}
