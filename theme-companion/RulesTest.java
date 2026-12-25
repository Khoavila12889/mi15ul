package vn.dashboard.theme;
import java.util.Set;
public class RulesTest {
    public static void main(String[] args) throws Exception {
        for(int i=0;i<3;i++){
            for(int j=0;j<3;j++) assert Rules.verify(i,Rules.SAMPLES[j])==(i==j?0:2);
            assert Rules.verify(i,null)==3;
            assert Rules.verify(i,"none")==3;
            assert Rules.verify(i,Rules.SAMPLES[i].substring(0,40))==3;
        }
        assert Rules.verify(1,Rules.SAMPLES[1].substring(0,82)+Rules.SAMPLES[2].substring(82))==2;
        String history="";
        for(int i=0;i<45;i++) history=Rules.history(history,"event "+i);
        assert history.split("\n").length==45; // trần lịch sử 200 từ bản Nhật ký realtime
        assert history.startsWith("event 44\n") && history.endsWith("event 0");
        assert !Rules.fresh(-1) && Rules.fresh(0) && Rules.fresh(660000) && !Rules.fresh(660001);
        assert Rules.english(Set.of("settings","about phone","wi-fi","bluetooth"));
        assert !Rules.english(Set.of("settings","wi-fi","bluetooth","xiaomi account"));
        assert !Rules.english(Set.of("apps","battery","my device","bluetooth"));
        assert Rules.vietnamese(Set.of("cài đặt","thiết bị của tôi"));
        assert !Rules.english(Set.of("cài đặt","thiết bị của tôi","wi-fi","bluetooth"));
        assert Rules.apply("áp dụng") && Rules.apply("apply") && Rules.apply("应用");
        assert Rules.apply("Áp dụng mục đã chọn") && Rules.apply("Apply selected")
            && Rules.apply("立即应用") && Rules.apply("  Áp   dụng ");
        assert !Rules.apply("đã áp dụng") && !Rules.apply("applied") && !Rules.apply("已应用")
            && !Rules.apply("buy") && !Rules.apply("tải xuống");
        assert Rules.dismiss("Tôi biết") && Rules.dismiss("知道了") && !Rules.dismiss("áp dụng");
        assert Rules.recover(1,660000,2,true,1);
        assert !Rules.recover(1,660001,2,true,0);
        assert !Rules.recover(1,-1,2,true,0);
        assert !Rules.recover(1,0,1,true,0);
        assert !Rules.recover(1,0,2,false,0);
        assert !Rules.recover(1,0,2,true,2);
        assert Rules.misses(1,0,0)==1;
        assert Rules.misses(1,1,100)==1;
        assert Rules.misses(1,1,30000)==2;
        assert Rules.misses(1,2,660001)==1; // timing counter resets; pending flag preserves incident
        assert Rules.effectiveMisses(1,true)==2 && Rules.effectiveMisses(1,false)==1;
        assert !Rules.recover(1,660001,Rules.effectiveMisses(1,true),true,0); // stale: measure first
        assert Rules.recover(1,0,Rules.effectiveMisses(1,true),true,0); // fresh after unlock
        assert Rules.retryAllowed(2,0) && !Rules.retryAllowed(3,0) && Rules.retryAllowed(3,1800001);
        assert Rules.effectiveAttempts(2,2,2,0)==0 && Rules.effectiveAttempts(3,0,0,0)==2;
        assert Rules.lifecycleRecover(true,true) && !Rules.lifecycleRecover(true,false) && !Rules.lifecycleRecover(false,true);
        assert java.util.Arrays.equals(Rules.lifecycleDelays(),new long[]{2000,4000,7000});
        assert Rules.misses(0,2,30000)==0;
        assert Rules.compare("a","a")==0;
        assert Rules.compare("a","b")==2;
        assert Rules.compare("a","")==1;
        assert Rules.compare("","b")==3;
        for(int state:new int[]{0,2,3,4}) assert !Rules.recover(state,0,3,true,0);
        if(args.length>0){
            int eligible=0,restored=0;
            long last=0;
            int confirmed=0;
            for(String line:java.nio.file.Files.readAllLines(java.nio.file.Path.of(args[0]))){
                long now=Long.parseLong(line.split(" ")[0])*1000L;
                int state=Integer.parseInt(line.split(" ")[1]);
                int previous=confirmed;
                confirmed=Rules.misses(state,confirmed,now-last);
                if(state!=1 || now-last>660000) assert confirmed<2;
                last=now;
                if(state==0 && previous>0) restored++;
                if(Rules.recover(state,0,confirmed,true,0)) eligible++;
            }
            assert eligible==4 && restored==1;
            System.out.println("Replay: 4 eligible opportunities, 1 restoration");
        }
        System.out.println("Rules passed");
    }
}
