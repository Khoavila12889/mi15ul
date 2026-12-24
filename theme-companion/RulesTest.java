package vn.dashboard.theme;
import java.util.Set;
public class RulesTest {
    public static void main(String[] args) throws Exception {
        String history="";
        for(int i=0;i<45;i++) history=Rules.history(history,"event "+i);
        assert history.split("\n").length==30;
        assert history.startsWith("event 44\n") && history.endsWith("event 15");
        assert !Rules.fresh(-1) && Rules.fresh(0) && Rules.fresh(660000) && !Rules.fresh(660001);
        assert Rules.english(Set.of("settings","about phone","wi-fi","bluetooth"));
        assert !Rules.english(Set.of("settings","wi-fi","bluetooth","xiaomi account"));
        assert !Rules.english(Set.of("apps","battery","my device","bluetooth"));
        assert Rules.vietnamese(Set.of("cài đặt","thiết bị của tôi"));
        assert !Rules.english(Set.of("cài đặt","thiết bị của tôi","wi-fi","bluetooth"));
        assert Rules.apply("áp dụng") && Rules.apply("apply") && Rules.apply("应用");
        assert !Rules.apply("apply now") && !Rules.apply("buy");
        assert Rules.recover(1,660000,2,true,1);
        assert !Rules.recover(1,660001,2,true,0);
        assert !Rules.recover(1,-1,2,true,0);
        assert !Rules.recover(1,0,1,true,0);
        assert !Rules.recover(1,0,2,false,0);
        assert !Rules.recover(1,0,2,true,2);
        assert Rules.misses(1,0,0)==1;
        assert Rules.misses(1,1,100)==1;
        assert Rules.misses(1,1,30000)==2;
        assert Rules.misses(1,2,660001)==1;
        assert Rules.misses(0,2,30000)==0;
        assert Rules.compare("a","a")==0;
        assert Rules.compare("a","b")==2;
        assert Rules.compare("a","")==1;
        assert Rules.compare("","b")==3;
        for(int state:new int[]{0,2,3,4}) assert !Rules.recover(state,0,3,true,0);
        if(args.length>0){
            int misses=0,eligible=0,restored=0;
            long last=0;
            int confirmed=0;
            for(String line:java.nio.file.Files.readAllLines(java.nio.file.Path.of(args[0]))){
                long now=Long.parseLong(line.split(" ")[0])*1000L;
                int state=Integer.parseInt(line.split(" ")[1]);
                confirmed=Rules.misses(state,confirmed,now-last);
                if(state!=1 || now-last>660000) assert confirmed<2;
                last=now;
                if(state==0 && misses>0) restored++;
                misses=state==1?misses+1:0;
                if(Rules.recover(state,0,misses,true,0)) eligible++;
            }
            assert eligible==24 && restored==1;
            System.out.println("Replay: 24 eligible samples, 1 restoration");
        }
        System.out.println("Rules passed");
    }
}
