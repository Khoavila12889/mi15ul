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
        },30000);
    }

    // A denied lookup is unknown. Only a confirmed absent or empty file means missing.
    static int read(String reference){
        try{
            if(!Os.access(dir,OsConstants.R_OK|OsConstants.X_OK)) return 3;
            long size;
            try { size=Os.stat(file).st_size; }
            catch(ErrnoException e){return e.errno==OsConstants.ENOENT?1:3;}
            if(size==0) return 1;
            if(size>8388608) return 3;
            MessageDigest digest=MessageDigest.getInstance("SHA-1");
            try(FileInputStream in=new FileInputStream(file)){
                byte[] buf=new byte[8192];
                int n,total=0;
                while((n=in.read(buf))!=-1){
                    total+=n;
                    if(total>size) return 3;
                    digest.update(buf,0,n);
                }
                if(total!=size) return 3;
            }
            StringBuilder hex=new StringBuilder();
            for(byte b:digest.digest()) hex.append(Integer.toHexString((b&255)+256).substring(1));
            return Rules.compare(reference,hex.toString());
        }catch(Exception denied){return 3;}
    }
    static void run(Context context,Runnable done){
        Context c=context.getApplicationContext();
        SharedPreferences p=Main.prefs(c);
        String reference=p.getString("baseline","");
        long before=p.getLong("time",0);
        if(reference.isEmpty() || !Guard.known(p.getString("id",""))){
            done.run();
            return;
        }
        worker.execute(()->{
            int state=read(reference);
            new Handler(Looper.getMainLooper()).post(()->{
                try{
                    if(p.getLong("time",0)!=before || !reference.equals(p.getString("baseline",""))) return;
                    p.edit().putString("probe",state==3?"Cần theo dõi qua ADB. ROM không cho đọc hoặc tệp chưa ổn định.":"Đọc được trạng thái tệp trực tiếp.").apply();
                    if(state!=3) Main.Report.record(c,state,p.getString("id",Guard.selectedId(c)),null,true);
                }finally{done.run();}
            });
        });
    }
}
