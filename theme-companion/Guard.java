package vn.dashboard.theme;

import android.accessibilityservice.AccessibilityService;
import android.accessibilityservice.GestureDescription;
import android.app.KeyguardManager;
import android.content.*;
import android.content.res.Resources;
import android.net.Uri;
import android.os.*;
import android.provider.Settings;
import android.view.accessibility.*;
import java.util.*;

public final class Guard extends AccessibilityService {
    static final String ID="68032def-097b-3a56-96bc-d462e077527b";
    // UUID = nameUUIDFromBytes("mtztool-theme:"+sha1(file .mtz)) — cùng công thức PC tool
    // (crates/adb-client hyperos.rs prepare_mtz_stage). MTZOS4.mtz -> ID, MTZVN2027.mtz -> ID_2027.
    // Đổi file .mtz trong assets thì tính lại ID_2027, sai ID là "Can't load resource".
    static final String ID_2027="1842e9fe-1f5d-324b-aa14-a7486e8b3d0d";
    static final String[] NAMES={"MTZVN","MTZVN","MTZVN 2027"}; // 2027.6 giữ title MTZVN như bản cũ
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
    static boolean enabledInSettings(Context c){
        String list=Settings.Secure.getString(c.getContentResolver(),
            Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES);
        if(list==null) return false;
        String full=c.getPackageName()+"/"+Guard.class.getName();
        String shortName=c.getPackageName()+"/."+Guard.class.getSimpleName();
        for(String item:list.split(":")) if(full.equalsIgnoreCase(item)||shortName.equalsIgnoreCase(item)) return true;
        return false;
    }
    // Kiểm tra độc lập với vòng đời service: ROM khoá/tắt Trợ năng hoặc giết tiến trình
    // có thể không gọi onDestroy(), nên chỉ dựa onDestroy sẽ mất sự kiện trong log.
    static synchronized void audit(Context c){
        SharedPreferences p=Main.prefs(c);
        boolean enabled=enabledInSettings(c);
        int state=enabled?(connected?2:1):0; // 0 tắt/khoá, 1 bật nhưng chưa nối, 2 đã nối
        int previous=p.getInt("accessibility_state",-1);
        if(previous==state) return;
        long now=System.currentTimeMillis();
        long since=p.getLong("accessibility_since",0);
        p.edit().putInt("accessibility_state",state).putLong("accessibility_since",now)
            .putBoolean("disconnected",state!=2).apply();
        if(state==0 && (previous>0 || p.getBoolean("auto",false))){
            String msg="⚠ MẤT TRỢ NĂNG: quyền đã bị tắt/khoá · không tự phục hồi được · "
                +"mở khoá bằng ADB rồi bật lại Giữ Cài đặt tiếng Việt";
            Retention.event(c,msg); Main.alert(c,msg);
        }else if(state==1 && previous!=2){
            Retention.event(c,"⚠ Trợ năng còn bật trong Cài đặt nhưng dịch vụ chưa kết nối");
        }else if(state==2 && previous==0){
            long minutes=since>0?Math.max(0,(now-since)/60000):0;
            Retention.event(c,"✓ Trợ năng đã bật lại"+(since>0?" sau "+minutes+" phút bị tắt/khoá":""));
        }
        Retention.update();
    }
    final Handler h=new Handler(Looper.getMainLooper());
    final Runnable scan=this::inspect;
    final Runnable scanManual=this::inspectManual;
    long pendingUntil;
    String openingId;
    boolean home;
    boolean fromMonitor;
    String lastDiag="chưa quét được trang Chủ đề";
    int dialogClicks, scrollTries;
    long openedAt;
    static Guard active;
    final BroadcastReceiver unlock=new BroadcastReceiver(){
        public void onReceive(Context c, Intent i){
            if(Intent.ACTION_USER_PRESENT.equals(i.getAction())
               || Intent.ACTION_SCREEN_ON.equals(i.getAction())) h.postDelayed(()->{
                if(allowed() && Main.prefs(Guard.this).getBoolean("overnight",false))
                    Probe.run(Guard.this,Guard::recover);
            },800);
        }
    };
    public void onServiceConnected(){
        if(active!=this){
            IntentFilter filter=new IntentFilter(Intent.ACTION_USER_PRESENT);
            filter.addAction(Intent.ACTION_SCREEN_ON);
            if(Build.VERSION.SDK_INT>=33) registerReceiver(unlock,filter,Context.RECEIVER_NOT_EXPORTED);
            else registerReceiver(unlock,filter);
        }
        active=this;
        connected=true;
        audit(this);
        Retention.event(this,"Đã kết nối Trợ năng");
        Retention.update();
        if(Retention.enabled(this)) Probe.run(this,Guard::recover);
    }
    static void recover(){
        Guard g=active;
        if(g==null || g.pendingUntil!=0) return;
        SharedPreferences p=Main.prefs(g);
        if(p.getInt("state",-1)!=1) return;
        long failureAge=System.currentTimeMillis()-p.getLong("last_failure",0);
        int attempts=Rules.effectiveAttempts(p.getInt("launch_tries",0),p.getInt("click_tries",0),
            p.getInt("verify_tries",0),failureAge);
        String why=null;
        if(!p.getBoolean("auto",false)) why="Tự áp lại đang tắt";
        else if(!p.getBoolean("overnight",false)) why="Phục hồi qua đêm đang tắt";
        else if(g.getSystemService(KeyguardManager.class).isKeyguardLocked()) why="máy đang khoá, chờ mở khoá";
        else if(!g.getSystemService(PowerManager.class).isInteractive()) why="màn hình tắt, chờ mở khoá";
        else if(selectedId(g).isEmpty()) why="chưa đồng bộ ID theme";
        else if(attempts>=2) why="đã thử lỗi nhiều lần, đang nghỉ chờ thử lại";
        else if(Rules.effectiveMisses(p.getInt("misses",0),p.getBoolean("pending_recovery",false))<2)
            why="đang đo xác nhận lần 2";
        if(why!=null){
            long now=System.currentTimeMillis();
            if(!why.equals(p.getString("recover_why","")) || now-p.getLong("recover_why_at",0)>300000)
                p.edit().putString("recover_why",why).putLong("recover_why_at",now).apply();
            else return;
            Retention.event(g,"Thiếu tệp nhưng chưa tự áp: "+why);
            return;
        }
        if(Rules.recover(p.getInt("state",-1),System.currentTimeMillis()-p.getLong("time",0),
           Rules.effectiveMisses(p.getInt("misses",0),p.getBoolean("pending_recovery",false)),
           true,attempts)){
            Retention.event(g,"Thiếu tệp xác nhận, tự áp lại "+selectedName(g)+" ngay");
            g.open(true);
        }
    }
    public void onInterrupt(){cancel();}
    public boolean onUnbind(Intent intent){
        if(active==this) connected=false;
        audit(this);
        cancel();
        return super.onUnbind(intent);
    }
    public void onDestroy(){
        if(active==this){
            unregisterReceiver(unlock);active=null;connected=false;
            audit(this);
            Retention.update();
        }
        cancel();super.onDestroy();
    }
    void cancel(){pendingUntil=0;home=false;h.removeCallbacksAndMessages(null);}
    boolean allowed(){
        // Theme Việt hoá hiển thị chuỗi tiếng Việt trên locale English (máy nội địa),
        // nên KHÔNG đòi locale vi — đòi vi là chặn mọi lần tự áp lại (lỗi 19:34 24/12).
        return Main.prefs(this).getBoolean("auto",false)
            && !getSystemService(KeyguardManager.class).isKeyguardLocked();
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
        if(elapsed>=0 && elapsed<180000) return;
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
                pendingUntil=SystemClock.elapsedRealtime()+25000;
                openedAt=SystemClock.elapsedRealtime();
                dialogClicks=0; scrollTries=0;
                lastDiag="chưa quét được trang Chủ đề";
                note((missing?"Thiếu tệp. Đang tìm ":"Settings hiện tiếng Anh. Đang tìm ")+selectedName(this)+"…");
                // Quét lặp mỗi 1,2 giây trong lúc chờ: trang Chủ đề tĩnh sau khi tải
                // có thể không phát thêm sự kiện Trợ năng, quét một lần lúc 700ms là hụt nút.
                Runnable loop=new Runnable(){public void run(){
                    if(pendingUntil==0) return;
                    inspect();
                    if(pendingUntil!=0) h.postDelayed(this,1200);
                }};
                h.postDelayed(loop,700);
                h.postDelayed(()->{
                    if(pendingUntil!=0){
                        pendingUntil=0;
                        fail("click_tries","Lỗi nhấn: chưa tìm thấy nút Áp dụng ("+lastDiag+"). Sẽ thử lại có giới hạn.");
                    }
                },25500);
                return;
            }catch(ActivityNotFoundException | SecurityException ignored){}
        }
        fail("launch_tries","Lỗi khởi chạy: không mở được Chủ đề. Sẽ thử lại có giới hạn.");
    }
    void fail(String key,String msg){
        SharedPreferences p=Main.prefs(this); long now=System.currentTimeMillis();
        p.edit().putInt(key,p.getInt(key,0)+1).putLong("last_failure",now)
            .putLong("attempt",now-120000L).apply(); // retry after ~60s, still bounded per error type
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
        if(root==null || !expected.contentEquals(String.valueOf(root.getPackageName()))){
            if(applying) lastDiag="cửa sổ hiện tại không phải Chủ đề";
            return;
        }
        Set<String> labels=new HashSet<>();
        ArrayDeque<AccessibilityNodeInfo> queue=new ArrayDeque<>();
        queue.add(root);
        AccessibilityNodeInfo button=null, dismissBtn=null, scrollable=null, bottomCta=null;
        android.graphics.Rect screen=new android.graphics.Rect();
        root.getBoundsInScreen(screen);
        long buttonScore=-1;
        int seen=0;
        // Trần 2000 node: trang chi tiết theme giàu node, trần 350 cũ có thể dừng
        // trước khi tới nút Áp dụng ở cuối cây.
        while(!queue.isEmpty() && seen++<2000){
            AccessibilityNodeInfo node=queue.remove();
            if(!expected.equals(String.valueOf(node.getPackageName()))) continue;
            if(applying && scrollable==null && node.isScrollable() && node.isVisibleToUser())
                scrollable=node;
            if(node.isVisibleToUser() && !node.isPassword() && !node.isEditable()){
                // Đọc cả text lẫn contentDescription: nút Chủ đề có bản chỉ ghi ở mô tả.
                String text=Rules.norm(node.getText()==null?"":node.getText().toString());
                String desc=Rules.norm(node.getContentDescription()==null?""
                    :node.getContentDescription().toString());
                if(!text.isEmpty()) labels.add(text);
                if(!desc.isEmpty()) labels.add(desc);
                if(applying && (Rules.apply(text) || Rules.apply(desc))){
                    AccessibilityNodeInfo target=clickableAncestor(node);
                    if(target!=null){
                        android.graphics.Rect b=new android.graphics.Rect();
                        target.getBoundsInScreen(b);
                        // Nhiều node cùng chữ Áp dụng thì chọn nút to/thấp nhất,
                        // không bỏ qua toàn bộ như bản cũ (if button!=null return).
                        long score=(long)b.width()*b.height()+b.bottom;
                        if(score>buttonScore){buttonScore=score;button=target;}
                    }else if(button==null) button=node; // chạm theo toạ độ ở bước nhấn
                }
                if(applying && dismissBtn==null && (Rules.dismiss(text) || Rules.dismiss(desc))){
                    AccessibilityNodeInfo target=clickableAncestor(node);
                    if(target!=null) dismissBtn=target;
                }
                if(applying && text.isEmpty() && desc.isEmpty() && node.isClickable()
                    && node.isEnabled()){
                    android.graphics.Rect b=new android.graphics.Rect();
                    node.getBoundsInScreen(b);
                    // Nút chính không chữ ở đáy trang chi tiết (view tuỳ biến).
                    if(screen.height()>0 && b.top>screen.top+screen.height()*3/4
                        && b.width()>screen.width()*2/5) bottomCta=node;
                }
            }
            for(int i=0;i<node.getChildCount();i++){
                AccessibilityNodeInfo child=node.getChild(i);
                if(child!=null) queue.add(child);
            }
        }
        if(!applying){
            if(home){
                if(Rules.vietnamese(labels)) note("Đã thấy nhãn tiếng Việt trong Cài đặt.");
                else if(Rules.english(labels)) open(false);
            }
            return;
        }
        String name=selectedName(this).toLowerCase(Locale.ROOT);
        boolean titleOk=false, otherTitle=false;
        for(String t:labels){
            if(t.contains(name)) titleOk=true;
            else if(t.contains("mtzvn")) otherTitle=true;
        }
        lastDiag="tiêu đề "+(titleOk?"khớp":"chưa khớp")+", nút Áp dụng "
            +(button!=null?"có":"không thấy")+", nhãn mẫu "+sampleLabels(labels);
        if(loadFailed(labels)){
            pendingUntil=0;
            fail("launch_tries","Lỗi khởi chạy: "+selectedName(this)+" chưa nạp vào Chủ đề (Can't load resource).");
            themeMissing(selectedName(this));
            return;
        }
        if(!titleOk && otherTitle && "mtzvn 2027".equals(name)){
            pendingUntil=0; // trang của bản khác: tuyệt đối không nhấn Áp dụng nhầm
            fail("launch_tries","Lỗi khởi chạy: Chủ đề mở nhầm bản khác, không áp dụng.");
            themeMissing(selectedName(this));
            return;
        }
        if(!allowed()) return;
        // Hộp thoại chắn trang (Tôi biết/Đồng ý) đóng trước rồi quét tiếp.
        if(button==null && dismissBtn!=null && dialogClicks<3){
            dialogClicks++;
            dismissBtn.performAction(AccessibilityNodeInfo.ACTION_CLICK);
            note("Đã đóng hộp thoại chắn trang Chủ đề, tìm nút Áp dụng tiếp.");
            return;
        }
        AccessibilityNodeInfo target=button;
        boolean bottomFallback=false;
        if(target==null && titleOk && bottomCta!=null
            && SystemClock.elapsedRealtime()-openedAt>6000){
            target=bottomCta; bottomFallback=true;
        }
        if(titleOk && target!=null){
            pendingUntil=0;
            boolean clicked=target.performAction(AccessibilityNodeInfo.ACTION_CLICK);
            if(!clicked) clicked=tapNode(target);
            if(clicked){
                Main.prefs(this).edit().putBoolean("verify_pending",true)
                    .putLong("clicked_at",System.currentTimeMillis()).apply();
                h.postDelayed(()->Probe.run(this,()->{}),20000);
                note("Đã nhấn Áp dụng"+(bottomFallback?" (nút đáy trang)":"")
                    +". Đang chờ xác minh tệp trở lại.");
                Main.alert(this,"Hoàn tất xác nhận nếu có, rồi mở lại Cài đặt.");
            }else fail("click_tries","Lỗi nhấn: không nhấn được Áp dụng ("+lastDiag+"). Sẽ thử lại có giới hạn.");
            return;
        }
        // Chưa thấy nút: cuộn trang chi tiết xuống tìm nút dưới màn hình, tối đa 2 lần.
        if(titleOk && button==null && scrollable!=null && scrollTries<2
            && SystemClock.elapsedRealtime()-openedAt>4000){
            scrollTries++;
            scrollable.performAction(AccessibilityNodeInfo.ACTION_SCROLL_FORWARD);
        }
    }
    AccessibilityNodeInfo clickableAncestor(AccessibilityNodeInfo node){
        AccessibilityNodeInfo target=node;
        for(int i=0;i<8 && target!=null && !target.isClickable();i++) target=target.getParent();
        if(target!=null && target.isEnabled() && target.isVisibleToUser() && target.isClickable()
            && Main.THEME.equals(String.valueOf(target.getPackageName()))) return target;
        return null;
    }
    boolean tapNode(AccessibilityNodeInfo node){
        android.graphics.Rect b=new android.graphics.Rect();
        node.getBoundsInScreen(b);
        if(b.width()<=0 || b.height()<=0) return false;
        android.graphics.Path path=new android.graphics.Path();
        path.moveTo(b.centerX(),b.centerY());
        GestureDescription gesture=new GestureDescription.Builder()
            .addStroke(new GestureDescription.StrokeDescription(path,0,80)).build();
        return dispatchGesture(gesture,null,null);
    }
    static String sampleLabels(Set<String> labels){
        StringBuilder sb=new StringBuilder("[");
        int n=0;
        for(String t:labels){
            if(t.length()>24) continue;
            if(n>0) sb.append(", ");
            sb.append(t);
            if(++n>=10) break;
        }
        return sb.append("]").toString();
    }
}
