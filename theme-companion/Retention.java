package vn.dashboard.theme;

import android.app.*;
import android.content.*;
import android.os.*;
import java.util.*;

public final class Retention extends Service {
    private static final int ID=51;
    private static final String CHANNEL="retention";
    private static Retention current;
    private final Handler handler=new Handler(Looper.getMainLooper());
    private String displayed="";

    static boolean enabled(Context c){
        SharedPreferences p=Main.prefs(c);
        return p.getBoolean("auto",false) && p.getBoolean("overnight",false);
    }
    static boolean running(){return current!=null;}
    static void event(Context c,String text){
        SharedPreferences p=Main.prefs(c);
        String line=android.text.format.DateFormat.format("dd/MM HH:mm:ss",System.currentTimeMillis())+"   "+text;
        p.edit().putString("events",Rules.history(p.getString("events",""),line)).apply();
    }
    static void sync(Context c){
        Intent intent=new Intent(c,Retention.class);
        if(!enabled(c)){c.stopService(intent);return;}
        if(running()) return;
        try{c.startForegroundService(intent);}
        catch(IllegalStateException | SecurityException e){blocked(c);}
    }
    private static void blocked(Context c){
        String msg="Dịch vụ nền chưa chạy. Mở Dashboard để thử lại.";
        event(c,msg);
        Main.alert(c,msg);
    }
    static String status(Context c){
        SharedPreferences p=Main.prefs(c);
        if(!enabled(c)) return "Theo dõi nền đang tắt";
        if(!running()) return "Dịch vụ theo dõi đã dừng";
        long age=System.currentTimeMillis()-p.getLong("time",0);
        if(!Rules.fresh(age)) return "Đang chờ dữ liệu mới";
        int state=p.getInt("state",3);
        if(state!=0) return Main.labels[state];
        return Guard.connected?"Đang theo dõi tệp Việt hóa":"Chỉ theo dõi · Thiếu Trợ năng, không tự phục hồi";
    }
    private Notification notification(String message){
        PendingIntent open=PendingIntent.getActivity(this,51,new Intent(this,Main.class)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),PendingIntent.FLAG_IMMUTABLE);
        return new Notification.Builder(this,CHANNEL).setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle("Dashboard Việt hóa").setContentText(message).setContentIntent(open)
            .setOnlyAlertOnce(true).setShowWhen(false).setOngoing(true).build();
    }
    static void update(){
        Retention s=current;
        if(s==null) return;
        String next=status(s);
        if(!next.equals(s.displayed)){
            s.displayed=next;
            s.getSystemService(NotificationManager.class).notify(ID,s.notification(next));
        }
    }
    private final Runnable poll=new Runnable(){
        public void run(){
            if(current!=Retention.this || !enabled(Retention.this)){stopSelf();return;}
            Guard.audit(Retention.this);
            SharedPreferences p=Main.prefs(Retention.this);
            long age=System.currentTimeMillis()-p.getLong("time",0);
            Runnable finish=()->{
                if(current!=Retention.this || !enabled(Retention.this)) return;
                Main.check(Retention.this);
                update();
                handler.postDelayed(this,60000L);
            };
            // Reuse a recent shell measurement instead of hashing the same file twice.
            if(age>=0 && age<50000) finish.run();
            else Probe.run(Retention.this,finish);
        }
    };
    public int onStartCommand(Intent intent,int flags,int id){
        if(!enabled(this)){stopSelf();return START_NOT_STICKY;}
        if(current==this) return START_STICKY;
        NotificationManager nm=getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL,"Phục hồi qua đêm",NotificationManager.IMPORTANCE_LOW));
        try{startForeground(ID,notification("Đang kiểm tra tệp Việt hóa…"));}
        catch(IllegalStateException | SecurityException e){blocked(this);stopSelf();return START_NOT_STICKY;}
        current=this;
        event(this,"Đã bật theo dõi nền");
        handler.postDelayed(poll,5000);
        return START_STICKY;
    }
    public void onTaskRemoved(Intent rootIntent){
        if(enabled(this)) Main.scheduleRecovery(this); // user swipe: recover only if still enabled
        super.onTaskRemoved(rootIntent);
    }
    public void onDestroy(){
        handler.removeCallbacksAndMessages(null);
        boolean wasCurrent=current==this;
        if(wasCurrent){current=null;event(this,"Đã dừng theo dõi nền");}
        if(wasCurrent && enabled(this)) Main.scheduleRecovery(this); // never restart after user turns it off
        super.onDestroy();
    }
    public IBinder onBind(Intent i){return null;}
}
