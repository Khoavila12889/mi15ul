package vn.dashboard.theme;

import java.util.Set;

final class Rules {
    // Settings, SystemUI, Gallery. Only compare against reviewed packages.
    static final String[] PACKS={"MTZVN","MTZVN 2027.6","MTZVN 2027.3"};
    static final String[] SAMPLES={
        "136d6153a7d43882dff243543663069c3b7dd7df:5dfd71100ee5e3d36743b7bd51d1222feb3d9cc6:9739120ef3f94aee91e95bf43a8ddab037e37e98",
        "558359b4b79a887cd04a988788f4aeb42aa5dcb7:a1c53492a4b5bd262712599d0d939655e8234cd5:977ad687cb13611674ccef629e620ebe60ac43f4",
        "773813192c59cc5e7f100cdebcfd8e9441bf8316:f1888e9ca55e76ad448e295d0312882854c67f50:f8186830384e05e3c883ea71ed871dc30df5dde2"
    };
    static int identify(String sample){
        for(int i=0;i<SAMPLES.length;i++) if(SAMPLES[i].equals(sample)) return i;
        return -1;
    }
    static int verify(int pack,String sample){
        if(sample==null || !sample.matches("[a-f0-9]{40}(:[a-f0-9]{40}){2}")) return 3;
        return identify(sample)==pack?0:2;
    }
    static boolean fresh(long age){return age>=0 && age<=660000;}
    static String history(String previous,String entry){
        String[] lines=(entry+"\n"+previous).split("\n",201);
        return String.join("\n",java.util.Arrays.copyOf(lines,Math.min(200,lines.length))).trim();
    }
    static int misses(int state,int previous,long age){
        if(state!=1) return 0;
        if(previous==0 || !fresh(age)) return 1;
        return age>=10000?2:previous;
    }
    static int compare(String expected,String actual){
        if(actual.isEmpty()) return 1;
        if(expected.isEmpty()) return 3;
        return expected.equals(actual)?0:2;
    }
    static boolean recover(int state, long age, int misses, boolean knownTheme, int attempts) {
        return state==1 && fresh(age) && misses>=2 && knownTheme && attempts<2;
    }
    // Pending incident survives a long sleep, but recover() still needs a fresh measurement.
    static int effectiveMisses(int misses,boolean pending){return pending?Math.max(2,misses):misses;}
    // Separate launch/click/verify budgets: 3 recent failures each, then a 10-minute rest.
    // Two temporary failures therefore never exhaust recovery for the whole incident.
    static boolean retryAllowed(int failures,long lastFailureAge){
        return failures<3 || lastFailureAge>600000L;
    }
    static int effectiveAttempts(int launch,int click,int verify,long lastFailureAge){
        return retryAllowed(launch,lastFailureAge)&&retryAllowed(click,lastFailureAge)
            &&retryAllowed(verify,lastFailureAge)?0:2;
    }
    static boolean lifecycleRecover(boolean auto,boolean overnight){return auto&&overnight;}
    static long[] lifecycleDelays(){return new long[]{2000L,4000L,7000L};}
    static int count(Set<String> texts,String... options) {
        int n=0;
        for(String s:options) if(texts.contains(s)) n++;
        return n;
    }
    static boolean english(Set<String> t) {
        return t.contains("settings") && count(t,"about phone","my device","wi-fi","bluetooth",
            "mobile networks","more connectivity options","personalization","wallpaper & personalization",
            "apps","battery","sound & vibration","display & brightness","lock screen","notifications & status bar",
            "home screen","xiaomi account","search settings","search in settings")>=3
            && count(t,"my device","mobile networks","about phone","more connectivity options",
            "wallpaper & personalization","search settings","search in settings","sound & vibration",
            "display & brightness","lock screen","notifications & status bar","home screen","battery","apps")>=1;
    }
    static boolean vietnamese(Set<String> t) {
        return t.contains("cài đặt") && count(t,"thiết bị của tôi","giới thiệu điện thoại",
            "mạng di động","tìm kiếm cài đặt","màn hình chính","ứng dụng","pin","màn hình khóa",
            "âm thanh & rung","tùy chọn kết nối khác","tài khoản xiaomi")>=1;
    }
    static String norm(String s) {
        return s == null ? "" : s.trim().toLowerCase(java.util.Locale.ROOT)
            .replaceAll("\\s+", " ");
    }
    // Nút Áp dụng của Chủ đề đổi chữ theo ngôn ngữ/trang: chi tiết "Áp dụng",
    // chọn thành phần "Áp dụng mục đã chọn", bản Anh/Trung tương ứng.
    // Khớp tuyệt đối 3 chữ cũ là nguyên nhân log 07:02:50 25/12 không tìm thấy nút.
    // Vẫn loại trạng thái đã áp ("đã áp dụng"/"applied"/"已应用") để không nhấn nhầm.
    static boolean apply(String s) {
        String t = norm(s);
        if (t.contains("đã áp dụng") || t.contains("applied") || t.contains("已应用")
            || t.contains("đang dùng") || t.contains("in use") || t.contains("使用中")) return false;
        switch (t) {
            case "áp dụng": case "áp dụng mục đã chọn": case "áp dụng ngay":
            case "apply": case "apply selected": case "apply now":
            case "应用": case "立即应用": case "应用所选": case "应用主题": case "使用":
                return true;
            default:
                return false;
        }
    }
    // Hộp thoại chắn trang chi tiết (vd "Tôi biết" lần đầu mở theme) phải đóng trước.
    static boolean dismiss(String s) {
        switch (norm(s)) {
            case "tôi biết": case "đã hiểu": case "đồng ý": case "ok":
            case "i know": case "got it": case "知道了": case "确定":
                return true;
            default:
                return false;
        }
    }
}
