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
        return c.getSharedPreferences("monitor", MODE_PRIVATE);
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
                prefs(c).edit().remove("time").remove("misses").remove("tries").remove("warned").remove("disconnected").apply();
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
            String id = i.getStringExtra("theme");
            String digest=i.getStringExtra("digest");
            record(c,state,id,digest,false);
        }
        static void record(Context c,int state,String id,String digest,boolean direct){
            SharedPreferences p=prefs(c);
            boolean changed=p.getInt("state",-1)!=state || !p.contains("time");
            SharedPreferences.Editor e = p.edit().putInt("state",state).putLong("time",System.currentTimeMillis());
            e.putBoolean("direct",direct);
            if(!direct && state==0 && Guard.ID.equalsIgnoreCase(id) && digest!=null && digest.matches("[0-9a-f]{40}")){
                if(!digest.equals(p.getString("baseline",""))) e.putString("probe","Đã lưu mẫu. Nhấn Kiểm tra lại trạng thái để thử đọc trực tiếp.");
                e.putString("baseline",digest);
            }
            if(!Guard.ID.equalsIgnoreCase(id)) e.remove("baseline").remove("probe");
            if (id!=null && id.matches("[a-fA-F0-9-]{36}")) e.putString("id",id);
            int misses=Rules.misses(state,p.getInt("misses",0),System.currentTimeMillis()-p.getLong("time",0));
            e.putInt("misses",misses).remove("warned");
            if(id==null || !Guard.ID.equalsIgnoreCase(id)) e.remove("id");
            if(state==0){
                if(p.getInt("misses",0)>0) e.putString("last","Tệp đã trở lại. Mở Cài đặt để kiểm tra bản dịch.");
                e.remove("tries");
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
    static final String[] labels = {"Có tệp Việt hóa Cài đặt","Thiếu tệp Việt hóa Cài đặt","Nội dung tệp Cài đặt đã đổi","ADB không đọc được thư mục theme","Tiếng Việt không còn là ngôn ngữ chính"};
    Dashboard dashboard;
    void openTheme() {
        String id=Guard.ID;
        if (!id.isEmpty()) for(String suffix:new String[]{".module.detail.view.ThemeDetailActivity",".activity.ThemeDetailActivity"}) {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse("ViewLocalResource://view.local.resource#"+id))
                    .setClassName(THEME,THEME+suffix).putExtra("REQUEST_RESOURCE_CODE","theme").putExtra("REQUEST_SOURCE_TYPE",1));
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
        if(Build.VERSION.SDK_INT>=33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=0)
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},1);
    }
    final Handler handler=new Handler(Looper.getMainLooper());
    final Runnable tick=new Runnable(){public void run(){dashboard.refresh();handler.postDelayed(this,5000);}};
    protected void onResume(){super.onResume();Retention.sync(this);tick.run();}
    protected void onPause(){handler.removeCallbacks(tick);super.onPause();}
}
