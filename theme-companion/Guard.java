package vn.dashboard.theme;

import android.accessibilityservice.AccessibilityService;
import android.app.KeyguardManager;
import android.content.*;
import android.content.res.Resources;
import android.net.Uri;
import android.os.*;
import android.view.accessibility.*;
import java.util.*;

public final class Guard extends AccessibilityService {
    static final String ID="68032def-097b-3a56-96bc-d462e077527b";
    static volatile boolean connected;
    final Handler h=new Handler(Looper.getMainLooper());
    final Runnable scan=this::inspect;
    long pendingUntil;
    boolean home;
    boolean fromMonitor;
    static Guard active;
    final BroadcastReceiver unlock=new BroadcastReceiver(){
        public void onReceive(Context c, Intent i){
            if(Intent.ACTION_USER_PRESENT.equals(i.getAction())) h.postDelayed(()->{
                if(allowed() && Main.prefs(Guard.this).getBoolean("overnight",false))
                    Probe.run(Guard.this,Guard::recover);
            },1500);
        }
    };
    public void onServiceConnected(){
        if(active!=this){
            IntentFilter filter=new IntentFilter(Intent.ACTION_USER_PRESENT);
            if(Build.VERSION.SDK_INT>=33) registerReceiver(unlock,filter,Context.RECEIVER_NOT_EXPORTED);
            else registerReceiver(unlock,filter);
        }
        active=this;
        connected=true;
        Main.prefs(this).edit().remove("disconnected").apply();
        Retention.event(this,"Đã kết nối Trợ năng");
        Retention.update();
        if(Retention.enabled(this)) Probe.run(this,Guard::recover);
    }
    static void recover(){
        Guard g=active;
        if(g==null || !g.allowed() || g.pendingUntil!=0 ||
           !g.getSystemService(PowerManager.class).isInteractive()) return;
        SharedPreferences p=Main.prefs(g);
        if(p.getBoolean("overnight",false) && Rules.recover(p.getInt("state",-1),
           System.currentTimeMillis()-p.getLong("time",0),p.getInt("misses",0),
           ID.equalsIgnoreCase(p.getString("id","")),p.getInt("tries",0))) g.open(true);
    }
    public void onInterrupt(){cancel();}
    public void onDestroy(){
        if(active==this){
            unregisterReceiver(unlock);active=null;connected=false;
            Retention.event(this,"Trợ năng đã ngắt kết nối");
            Retention.update();
        }
        cancel();super.onDestroy();
    }
    void cancel(){pendingUntil=0;home=false;h.removeCallbacksAndMessages(null);}
    boolean allowed(){
        return Main.prefs(this).getBoolean("auto",false)
            && !getSystemService(KeyguardManager.class).isKeyguardLocked()
            && "vi".equals(Resources.getSystem().getConfiguration().getLocales().get(0).getLanguage());
    }
    public void onAccessibilityEvent(AccessibilityEvent e){
        if(!allowed()){cancel();return;}
        String pkg=String.valueOf(e.getPackageName());
        if("com.android.settings".equals(pkg)){
            if(e.getEventType()==AccessibilityEvent.TYPE_WINDOW_STATE_CHANGED){
                String cls=String.valueOf(e.getClassName());
                if(cls.startsWith("com.android.settings.")) home=cls.equals("com.android.settings.MainSettings") || cls.equals("com.android.settings.Settings");
            }
            if(!home || pendingUntil!=0) return;
        }else if(!Main.THEME.equals(pkg) || pendingUntil==0) return;
        if(Build.VERSION.SDK_INT<29 || !h.hasCallbacks(scan)) h.postDelayed(scan,500);
    }
    void note(String msg){
        if(!msg.startsWith("Đã thấy nhãn")) Retention.event(this,msg);
        String line=android.text.format.DateFormat.format("HH:mm",System.currentTimeMillis())+" · "+msg;
        Main.prefs(this).edit().putString("last",line).apply();
    }
    void open(boolean missing){
        SharedPreferences p=Main.prefs(this);
        long now=System.currentTimeMillis();
        long elapsed=now-p.getLong("attempt",0);
        if(elapsed>=0 && elapsed<600000) return;
        fromMonitor=missing;
        p.edit().putLong("attempt",now).apply();
        if(missing) p.edit().putInt("tries",p.getInt("tries",0)+1).apply();
        home=false;
        for(String suffix:new String[]{".module.detail.view.ThemeDetailActivity",".activity.ThemeDetailActivity"}){
            try{
                startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse("ViewLocalResource://view.local.resource#"+ID))
                    .setClassName(Main.THEME,Main.THEME+suffix).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    .putExtra("REQUEST_RESOURCE_CODE","theme").putExtra("REQUEST_SOURCE_TYPE",1));
                pendingUntil=SystemClock.elapsedRealtime()+12000;
                note(missing?"Thiếu tệp. Đang tìm MTZVN…":"Settings hiện tiếng Anh. Đang tìm MTZVN…");
                h.postDelayed(scan,700);
                h.postDelayed(()->{
                    if(pendingUntil!=0){
                        pendingUntil=0;
                        note("Chưa xác nhận đúng nút Áp dụng. Kiểm tra MTZVN.");
                        Main.alert(this,"Hãy kiểm tra và áp dụng MTZVN trong Chủ đề.");
                    }
                },12500);
                return;
            }catch(ActivityNotFoundException | SecurityException ignored){}
        }
        note("Không thể mở Chủ đề. Kiểm tra xem ứng dụng có bị đóng băng.");
        Main.alert(this,"Hãy mở lại ứng dụng Chủ đề để áp MTZVN.");
    }
    void inspect(){
        if(!allowed()){cancel();return;}
        boolean applying=pendingUntil!=0;
        if(applying && fromMonitor){
            SharedPreferences p=Main.prefs(this);
            if(!p.getBoolean("overnight",false) || p.getInt("state",-1)!=1 ||
               !ID.equalsIgnoreCase(p.getString("id",""))){cancel();return;}
        }
        if(applying && SystemClock.elapsedRealtime()>pendingUntil) return;
        AccessibilityNodeInfo root=getRootInActiveWindow();
        String expected=applying?Main.THEME:"com.android.settings";
        if(root==null || !expected.contentEquals(String.valueOf(root.getPackageName()))) return;
        Set<String> labels=new HashSet<>();
        ArrayDeque<AccessibilityNodeInfo> queue=new ArrayDeque<>();
        queue.add(root);
        AccessibilityNodeInfo button=null;
        int seen=0;
        while(!queue.isEmpty() && seen++<350){
            AccessibilityNodeInfo node=queue.remove();
            if(!expected.equals(String.valueOf(node.getPackageName()))) continue;
            if(node.isVisibleToUser() && !node.isPassword() && !node.isEditable() && node.getText()!=null){
                String text=node.getText().toString().trim().toLowerCase(Locale.ROOT);
                labels.add(text);
                if(applying && Rules.apply(text)){
                    AccessibilityNodeInfo target=node;
                    for(int i=0;i<2 && target!=null && !target.isClickable();i++) target=target.getParent();
                    if(target!=null && target.isEnabled() && target.isVisibleToUser() && target.isClickable()
                        && Main.THEME.equals(String.valueOf(target.getPackageName()))){
                        if(button!=null) return;
                        button=target;
                    }
                }
            }
            for(int i=0;i<node.getChildCount();i++){
                AccessibilityNodeInfo child=node.getChild(i);
                if(child!=null) queue.add(child);
            }
        }
        if(!applying && home){
            if(Rules.vietnamese(labels)) note("Đã thấy nhãn tiếng Việt trong Cài đặt.");
            else if(Rules.english(labels)) open(false);
        }else if(applying && labels.contains("mtzvn") && button!=null && allowed()){
            pendingUntil=0;
            boolean clicked=button.performAction(AccessibilityNodeInfo.ACTION_CLICK);
            if(clicked) h.postDelayed(()->Probe.run(this,()->{}),20000);
            note(clicked?"Đã nhấn Áp dụng. Mở lại Cài đặt để xác minh.":"Không nhấn được Áp dụng.");
            Main.alert(this,clicked?"Hoàn tất xác nhận nếu có, rồi mở lại Cài đặt.":"Hãy nhấn Áp dụng trong Chủ đề.");
        }
    }
}
