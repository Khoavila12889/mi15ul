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
    // UUID = nameUUIDFromBytes("mtztool-theme:"+sha1(file .mtz)) — cùng công thức PC tool
    // (crates/adb-client hyperos.rs prepare_mtz_stage). MTZOS4.mtz -> ID, MTZVN2027.mtz -> ID_2027.
    // Đổi file .mtz trong assets thì tính lại ID_2027, sai ID là "Can't load resource".
    static final String ID_2027="8c63b8d6-4f10-3e2e-a3de-b9f614391d9b";
    static final String[] NAMES={"MTZVN","MTZVN 2027","MTZVN 2027"};
    static int selectedIndex(Context c){return Math.max(0,Math.min(2,Main.prefs(c).getInt("theme_pack",0)));}
    static String selectedId(Context c){
        int pack=selectedIndex(c);
        if(pack==0) return ID;
        SharedPreferences p=Main.prefs(c);
        return p.getString("local_"+pack,pack==1?ID_2027:"");
    }
    static String selectedName(Context c){return NAMES[selectedIndex(c)];}
    // Mở tay từ Dashboard: Guard canh trang Chủ đề 20 giây để bắt "Can't load resource"/mở nhầm bản.
    static void expectManual(Context c){
        Main.prefs(c).edit().putLong("manual_check_until",System.currentTimeMillis()+20000L)
            .putString("manual_check_name",selectedName(c)).apply();
    }
    static boolean loadFailed(java.util.Set<String> labels){
        for(String t:labels) if(t.contains("can't load")||t.contains("cannot load")
            ||t.contains("couldn't load")||t.contains("không tải được")) return true;
        return false;
    }
    void themeMissing(String name){
        Main.prefs(this).edit().remove("manual_check_until").remove("manual_check_name").apply();
        String msg="Chưa mở được "+Rules.PACKS[selectedIndex(this)]+". "
            +"Kiểm tra bản đã nhập rồi chạy Theo-doi.cmd để đồng bộ ID.";
        note(msg); Main.alert(this,msg);
        try{ startActivity(new Intent(this,Main.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            .putExtra("theme_missing",name)); }catch(Exception ignored){}
    }
    static volatile boolean connected;
    final Handler h=new Handler(Looper.getMainLooper());
    final Runnable scan=this::inspect;
    final Runnable scanManual=this::inspectManual;
    long pendingUntil;
    String openingId;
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
        long failureAge=System.currentTimeMillis()-p.getLong("last_failure",0);
        int attempts=Rules.effectiveAttempts(p.getInt("launch_tries",0),p.getInt("click_tries",0),
            p.getInt("verify_tries",0),failureAge);
        if(p.getBoolean("overnight",false) && Rules.recover(p.getInt("state",-1),
           System.currentTimeMillis()-p.getLong("time",0),
           Rules.effectiveMisses(p.getInt("misses",0),p.getBoolean("pending_recovery",false)),
           !selectedId(g).isEmpty(),attempts)) g.open(true);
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
        String pkg0=String.valueOf(e.getPackageName());
        if(Main.THEME.equals(pkg0) && pendingUntil==0
            && System.currentTimeMillis()<Main.prefs(this).getLong("manual_check_until",0)){
            if(Build.VERSION.SDK_INT<29 || !h.hasCallbacks(scanManual)) h.postDelayed(scanManual,600);
            return;
        }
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
        openingId=selectedId(this);
        if(openingId.isEmpty()){note("Chưa xác định ID. Chạy Theo-doi.cmd để đồng bộ.");return;}
        fromMonitor=missing;
        p.edit().putLong("attempt",now).apply(); // launch success/failure is counted below, not before
        home=false;
        for(String suffix:new String[]{".module.detail.view.ThemeDetailActivity",".activity.ThemeDetailActivity"}){
            try{
                startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse("ViewLocalResource://view.local.resource#"+selectedId(this)))
                    .setClassName(Main.THEME,Main.THEME+suffix).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    .putExtra("REQUEST_RESOURCE_CODE","theme").putExtra("REQUEST_SOURCE_TYPE",1)
                    .putExtra("REQUEST_APPLY_EVENT",true));
                pendingUntil=SystemClock.elapsedRealtime()+12000;
                note((missing?"Thiếu tệp. Đang tìm ":"Settings hiện tiếng Anh. Đang tìm ")+selectedName(this)+"…");
                h.postDelayed(scan,700);
                h.postDelayed(()->{
                    if(pendingUntil!=0){
                        pendingUntil=0;
                        fail("click_tries","Lỗi nhấn: chưa tìm thấy đúng nút Áp dụng. Sẽ thử lại có giới hạn.");
                    }
                },12500);
                return;
            }catch(ActivityNotFoundException | SecurityException ignored){}
        }
        fail("launch_tries","Lỗi khởi chạy: không mở được Chủ đề. Sẽ thử lại có giới hạn.");
    }
    void fail(String key,String msg){
        SharedPreferences p=Main.prefs(this); long now=System.currentTimeMillis();
        p.edit().putInt(key,p.getInt(key,0)+1).putLong("last_failure",now)
            .putLong("attempt",now-540000L).apply(); // retry after ~60s, still bounded per error type
        note(msg); Main.alert(this,msg);
        if(fromMonitor) h.postDelayed(()->Probe.run(this,Guard::recover),65000);
    }
    java.util.Set<String> themeLabels(){
        java.util.Set<String> labels=new HashSet<>();
        AccessibilityNodeInfo root=getRootInActiveWindow();
        if(root==null || !Main.THEME.equals(String.valueOf(root.getPackageName()))) return labels;
        ArrayDeque<AccessibilityNodeInfo> queue=new ArrayDeque<>(); queue.add(root);
        int seen=0;
        while(!queue.isEmpty() && seen++<350){
            AccessibilityNodeInfo node=queue.remove();
            if(node.isVisibleToUser() && !node.isPassword() && !node.isEditable() && node.getText()!=null)
                labels.add(node.getText().toString().trim().toLowerCase(Locale.ROOT));
            for(int i=0;i<node.getChildCount();i++){
                AccessibilityNodeInfo child=node.getChild(i);
                if(child!=null) queue.add(child);
            }
        }
        return labels;
    }
    void inspectManual(){
        SharedPreferences p=Main.prefs(this);
        if(System.currentTimeMillis()>=p.getLong("manual_check_until",0)) return;
        String name=p.getString("manual_check_name",selectedName(this));
        java.util.Set<String> labels=themeLabels();
        if(labels.isEmpty()){ h.postDelayed(scanManual,800); return; }
        if(loadFailed(labels)){ themeMissing(name); return; }
        if(labels.contains(name.toLowerCase(Locale.ROOT))){
            p.edit().remove("manual_check_until").remove("manual_check_name").apply();
            note("Đã mở "+name+". Cần kiểm tra tệp sau khi áp dụng.");
            return;
        }
        for(String other:NAMES) if(!other.equals(name) && labels.contains(other.toLowerCase(Locale.ROOT))){
            themeMissing(name); return; // mở nhầm bản cũ = bản đã chọn chưa nạp
        }
        h.postDelayed(scanManual,800);
    }
    void inspect(){
        if(!allowed()){cancel();return;}
        boolean applying=pendingUntil!=0;
        if(applying && !selectedId(this).equals(openingId)){cancel();return;}
        if(applying && fromMonitor){
            SharedPreferences p=Main.prefs(this);
            if(!p.getBoolean("overnight",false) || p.getInt("state",-1)!=1 ||
               selectedId(this).isEmpty()){cancel();return;}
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
        }else if(applying && loadFailed(labels)){
            pendingUntil=0;
            fail("launch_tries","Lỗi khởi chạy: "+selectedName(this)+" chưa nạp vào Chủ đề (Can't load resource).");
            themeMissing(selectedName(this));
        }else if(applying && !labels.contains(selectedName(this).toLowerCase(Locale.ROOT))
            && (labels.contains("mtzvn") || labels.contains("mtzvn 2027"))){
            pendingUntil=0; // trang của bản khác: tuyệt đối không nhấn Áp dụng nhầm
            fail("launch_tries","Lỗi khởi chạy: Chủ đề mở nhầm bản khác, không áp dụng.");
            themeMissing(selectedName(this));
        }else if(applying && labels.contains(selectedName(this).toLowerCase(Locale.ROOT)) && button!=null && allowed()){
            pendingUntil=0;
            boolean clicked=button.performAction(AccessibilityNodeInfo.ACTION_CLICK);
            if(clicked){
                Main.prefs(this).edit().putBoolean("verify_pending",true)
                    .putLong("clicked_at",System.currentTimeMillis()).apply();
                h.postDelayed(()->Probe.run(this,()->{}),20000);
                note("Đã nhấn Áp dụng. Đang chờ xác minh tệp trở lại.");
                Main.alert(this,"Hoàn tất xác nhận nếu có, rồi mở lại Cài đặt.");
            }else fail("click_tries","Lỗi nhấn: không nhấn được Áp dụng. Sẽ thử lại có giới hạn.");
        }
    }
}
