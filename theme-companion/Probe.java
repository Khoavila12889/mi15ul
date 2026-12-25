package vn.dashboard.theme;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.Handler;
import android.os.Looper;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import java.io.FileInputStream;
import java.security.MessageDigest;
import java.util.concurrent.Executors;
import java.util.concurrent.Executor;

final class Probe {
    private static final Executor worker=Executors.newSingleThreadExecutor();
    private static final String dir="/data/system/theme";
    private static final String file=dir+"/com.android.settings";
    private static boolean pending;
    static void confirm(Context context){
        if(pending) return;
        pending=true;
        Context app=context.getApplicationContext();
        new Handler(Looper.getMainLooper()).postDelayed(()->{
            pending=false;
            SharedPreferences p=Main.prefs(app);
            if(p.getInt("state",-1)==1 && p.getBoolean("auto",false) && p.getBoolean("overnight",false))
                run(app,()->{});
        },15000);
    }

    // A denied lookup is unknown. Only a confirmed absent or empty file means missing.
    static String hash(String file){
        try{
            if(!Os.access(dir,OsConstants.R_OK|OsConstants.X_OK)) return null;
            long size;
            try { size=Os.stat(file).st_size; }
            catch(ErrnoException e){return e.errno==OsConstants.ENOENT?"":null;}
            if(size==0) return "";
            if(size>8388608) return null;
            MessageDigest digest=MessageDigest.getInstance("SHA-1");
            try(FileInputStream in=new FileInputStream(file)){
                byte[] buf=new byte[8192];
                int n,total=0;
                while((n=in.read(buf))!=-1){
                    total+=n;
                    if(total>size) return null;
                    digest.update(buf,0,n);
                }
                if(total!=size) return null;
            }
            StringBuilder hex=new StringBuilder();
            for(byte b:digest.digest()) hex.append(Integer.toHexString((b&255)+256).substring(1));
            return hex.toString();
        }catch(Exception denied){return null;}
    }
    static void run(Context context,Runnable done){
        Context c=context.getApplicationContext();
        SharedPreferences p=Main.prefs(c);
        int pack=Guard.selectedIndex(c);
        long before=p.getLong("time",0);
        worker.execute(()->{
            String settings=hash(file);
            String sample=settings+":"+hash(dir+"/com.android.systemui")+":"+hash(dir+"/com.miui.gallery");
            int state="".equals(settings)?1:Rules.verify(pack,sample);
            new Handler(Looper.getMainLooper()).post(()->{
                try{
                    if(p.getLong("time",0)!=before || pack!=Guard.selectedIndex(c)) return;
                    if(state==3){
                        p.edit().putString("probe","Không đọc đủ tệp. Chạy Theo-doi.cmd qua ADB.").apply();
                        return;
                    }
                    p.edit().putString("probe",Main.labels[state]).apply();
                    Main.Report.record(c,state,sample,true);
                }finally{done.run();}
            });
        });
    }
}
