#!/usr/bin/env python3
"""Build MTZVN2027.mtz from MTZOS4.mtz (full Vietnamese strings, light+night).

Chuẩn Việt Nam 2027: ngày dd/MM/yyyy, thứ/tháng tiếng Việt, Âm lịch Việt Nam,
đồng hồ hiện năm + Đinh Mùi, preview đỏ/vàng 2027.
"""
import io, zipfile, re
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent
SRC = ROOT / "MTZOS4.mtz"
DST = ROOT / "MTZVN2027.mtz"
BOLD = "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf"
REG = "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf"

REPL = [
    ("Lịch Truyền thống Trung Quốc", "Âm lịch Việt Nam"),
    # 2027.6: description.xml GIỮ NGUYÊN byte bản MTZVN cũ (title MTZVN,
    # version 1.0) — chỉ patch tối thiểu Gallery/date trong module.
    # Nguyên nhân "Không thể kết nối mạng": nạp bằng Nhập .mtz trong Themes
    # bị ghi metadata bên thứ ba -> Áp dụng phải xác thực mạng Xiaomi.
    # Bản cũ áp được vì nạp qua PC tool (isThirdParties=false).
    # => Nạp 2027.6 bằng Dashboard PC (Nạp Theme), KHÔNG Nhập trong Themes.
]

# Gallery HyperOS mới đổi tên chuỗi (Photos/Today/Yesterday/Albums còn tiếng Anh
# dù khóa cũ home_page_label/today/yesterday đã Việt hoá). Bổ sung các khóa
# ứng viên của giao diện mới; khóa không tồn tại trong app sẽ bị bỏ qua.
# Địa điểm "越南，胡志明市" là kết quả geocode động của dịch vụ bản đồ theo
# locale/vùng hệ thống, theme không dịch được chuỗi động này.
GALLERY_STRINGS = {
    "photos": "Ảnh", "albums": "Album", "photo": "Ảnh", "album": "Album",
    "tab_photos": "Ảnh", "tab_albums": "Album",
    "photos_tab": "Ảnh", "albums_tab": "Album",
    "home_tab_photos": "Ảnh", "home_tab_albums": "Album",
    "main_tab_photos": "Ảnh", "main_tab_albums": "Album",
    "navigation_photos": "Ảnh", "navigation_albums": "Album",
    "bottom_tab_photos": "Ảnh", "bottom_tab_albums": "Album",
    "gallery_photos": "Ảnh", "gallery_albums": "Album",
    "photo_tab_label": "Ảnh", "album_tab_label": "Album",
    "tab_label_photos": "Ảnh", "tab_label_albums": "Album",
    "title_photos": "Ảnh", "title_albums": "Album",
    "photos_title": "Ảnh", "albums_title": "Album",
    "miui_photos": "Ảnh", "miui_albums": "Album",
    "home_photos_label": "Ảnh", "home_albums_label": "Album",
    "today_label": "Hôm nay", "yesterday_label": "Hôm qua",
    "date_today": "Hôm nay", "date_yesterday": "Hôm qua",
    "timeline_today": "Hôm nay", "timeline_yesterday": "Hôm qua",
    "header_today": "Hôm nay", "header_yesterday": "Hôm qua",
    "group_today": "Hôm nay", "group_yesterday": "Hôm qua",
    "search": "Tìm kiếm", "search_hint": "Tìm kiếm",
    "search_photos": "Tìm kiếm ảnh",
    "all_photos": "Tất cả ảnh", "recent": "Gần đây",
    "favorites": "Yêu thích", "videos": "Video",
    "screenshots": "Ảnh chụp màn hình",
    "location": "Vị trí", "unknown_location": "Không rõ vị trí",
    # Chuỗi thấy trên ảnh máy thật 24/12 (Photos/Today/Albums + menu) — khóa ứng viên bổ sung
    "home_photos": "Ảnh", "home_albums": "Album",
    "gallery_home_photos": "Ảnh", "gallery_home_albums": "Album",
    "main_photos": "Ảnh", "main_albums": "Album",
    "photos_and_videos": "Ảnh và video", "all_photos_and_videos": "Tất cả ảnh và video",
    "today": "Hôm nay", "yesterday": "Hôm qua",
    "gallery_map": "Bản đồ thư viện", "map": "Bản đồ",
    "cleaner": "Dọn dẹp", "recently_deleted": "Đã xoá gần đây",
    "settings": "Cài đặt", "turn_on": "Bật",
    "sync_cloud_tip": "Bật đồng bộ đám mây để sao lưu ảnh và video tự động",
    "photos_count": "%1$d ảnh", "search_photos_hint": "Tìm kiếm ảnh",
    "bottom_navigation_photos": "Ảnh", "bottom_navigation_albums": "Album",
    "nav_photos": "Ảnh", "nav_albums": "Album",
    "tab_home": "Ảnh", "tab_album": "Album",
    "home_page_photos": "Ảnh", "home_page_albums": "Album",
    "photo_home": "Ảnh", "album_home": "Album",
    "mi_gallery_photos": "Ảnh", "mi_gallery_albums": "Album",
}

def patch_gallery(text):
    missing = [(k, v) for k, v in GALLERY_STRINGS.items()
               if f'name="{k}"' not in text]
    extra = "".join(f'<string name="{k}">{v}</string>' for k, v in missing)
    for close in ("</resources>", "</MIUI_Theme_Values>"):
        if missing and close in text:
            text = text.replace(close, extra + close)
            break
    return text

def patch_xml(name, text):
    for a, b in REPL:
        text = text.replace(a, b)
    # Chuẩn ngày Việt Nam dd/MM/yyyy
    text = text.replace('name="fmt_date_long_year_month_day">d MMMM, yyyy<',
                        'name="fmt_date_long_year_month_day">dd/MM/yyyy<')
    text = text.replace('name="fmt_date_long_year_month">MMMM yyyy<',
                        'name="fmt_date_long_year_month">MM/yyyy<')
    text = re.sub(r'(name="miui_lock_screen_date[^"]*">"?EEEE)\s*\n?\s*dd/MM',
                  r'\1, dd/MM/yyyy', text)
    text = text.replace('name="common_format_date">MM/dd', 'name="common_format_date">dd/MM')
    return text

def patch_clock(text):
    text = text.replace(
        "format=\"%s, %d Tháng %d\" paras=\"@vh_thu,#date,#month+1\"",
        "format=\"%s, %d/%d/%d · Đinh Mùi\" paras=\"@vh_thu,#date,#month+1,#year\"")
    text = text.replace(
        "expression=\"@vh_thu_d+', ngày '+formatDate('d',#time_sys)+' tháng '+formatDate('M',#time_sys)\"",
        "expression=\"@vh_thu_d+', ngày '+formatDate('d',#time_sys)+' tháng '+formatDate('M',#time_sys)+' năm '+formatDate('yyyy',#time_sys)+', Đinh Mùi'\"")
    return text

def gradient(w, h, top, bottom):
    img = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        t = y / h
        d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bottom[i]-top[i])*t) for i in range(3)))
    return img

def center(d, y, s, font, fill, w=1080):
    tw = d.textlength(s, font=font)
    d.text(((w-tw)/2, y), s, font=font, fill=fill)

def _petal(d, cx, cy, w, h, fill, tilt=0):
    # cánh sen: giọt nước nhọn đầu, nghiêng theo tilt (độ)
    import math
    pts=[]
    for i in range(41):
        t=i/40*2*math.pi
        # teardrop: x=sin, y=-cos thu hẹp ở đỉnh
        x=math.sin(t)*(0.55+0.45*math.cos(t))
        y=math.cos(t)
        px,py=x*w/2,y*h/2
        a=math.radians(tilt)
        pts.append((cx+px*math.cos(a)-py*math.sin(a), cy+px*math.sin(a)+py*math.cos(a)))
    d.polygon(pts, fill=fill, outline=(255,235,180,160))

def _lotus(d, cx, cy, scale=1.0):
    gold=(255,205,90,240); pale=(255,228,158,235); deep=(242,172,62,235)
    for tilt,dx,c in [(-52,-215,deep),(52,215,deep),(-28,-125,pale),(28,125,pale),(0,0,gold)]:
        _petal(d, int(cx+dx*scale), int(cy+30*scale), int(215*scale), int(400*scale), c, tilt)
    d.arc([cx-int(340*scale), cy-int(30*scale), cx+int(340*scale), cy+int(270*scale)],
          18, 162, fill=(255,215,110,210), width=max(3,int(6*scale)))

def _mai(d, x, y, flip=1):
    # cành mai vàng góc trên: cành nâu + hoa 5 cánh vàng
    import math
    pts=[(x,y),(x+flip*150,y+90),(x+flip*290,y+130),(x+flip*400,y+230)]
    d.line(pts, fill=(70,35,20,255), width=14)
    d.line([(x+flip*150,y+90),(x+flip*230,y+210)], fill=(70,35,20,255), width=9)
    for fx,fy in [(90,55),(210,105),(330,160),(420,245),(240,215),(150,140)]:
        cx,cy=x+flip*fx,y+fy
        for a in range(0,360,72):
            px=cx+int(30*math.cos(math.radians(a))); py=cy+int(30*math.sin(math.radians(a)))
            d.ellipse([px-26,py-26,px+26,py+26], fill=(255,205,70,255))
        d.ellipse([cx-13,cy-13,cx+13,cy+13], fill=(230,120,30,255))

def _lantern(d, cx, cy, r=74):
    d.line([(cx,cy-r-90),(cx,cy-r)], fill=(255,215,120,255), width=5)
    d.ellipse([cx-r,cy-r,cx+r,cy+r], fill=(215,45,40,255), outline=(255,205,90,255), width=5)
    for k in (-0.55,0,0.55):
        d.arc([cx-int(r*abs(k))-8,cy-r,cx+int(r*abs(k))+8,cy+r],90,270,fill=(255,190,90,160),width=3)
        d.arc([cx-int(r*abs(k))-8,cy-r,cx+int(r*abs(k))+8,cy+r],270,90,fill=(255,190,90,160),width=3)
    d.rectangle([cx-26,cy-r-16,cx+26,cy-r+4], fill=(255,205,90,255))
    d.rectangle([cx-26,cy+r-4,cx+26,cy+r+16], fill=(255,205,90,255))
    for dx in range(-24,25,12):
        d.line([(cx+dx,cy+r+16),(cx+dx,cy+r+74)], fill=(255,205,90,255), width=4)

def _clouds(d, y, alpha=60):
    for cx in range(-80,1180,260):
        d.arc([cx,y,cx+200,y+110],180,360,fill=(255,215,130,alpha),width=5)
        d.arc([cx+60,y+34,cx+210,y+124],180,360,fill=(255,215,130,alpha-18),width=4)

def preview(kind):
    # Preview sáng tạo chuẩn Việt Nam 2027 — không tên tác giả.
    img = gradient(1080, 2340, (150, 14, 22), (70, 4, 10))
    d = ImageDraw.Draw(img, "RGBA")
    # hào quang + vòng tròn vàng kép
    for r,a in [(470,26),(420,34),(370,44)]:
        d.ellipse([540-r,860-r,540+r,860+r], fill=(255,180,60,a))
    d.ellipse([190,510,890,1210], outline=(255,208,92,235), width=7)
    d.ellipse([228,548,852,1172], outline=(255,208,92,110), width=3)
    # sao vàng nhỏ quanh vòng
    import math
    for a in range(0,360,30):
        cx=540+int(405*math.cos(math.radians(a))); cy=860+int(405*math.sin(math.radians(a)))
        d.polygon([(cx,cy-17),(cx+5,cy-5),(cx+17,cy),(cx+5,cy+5),(cx,cy+17),
                   (cx-5,cy+5),(cx-17,cy),(cx-5,cy-5)], fill=(255,220,120,220))
    _mai(d, -30, 60, 1); _mai(d, 1110, 60, -1)
    _lantern(d, 150, 470, 66); _lantern(d, 930, 470, 66)
    _clouds(d, 1960, 70); _clouds(d, 2060, 46)
    f_big = ImageFont.truetype(BOLD, 292)
    f_med = ImageFont.truetype(BOLD, 66)
    f_sm = ImageFont.truetype(REG, 47)
    f_xs = ImageFont.truetype(REG, 41)
    if kind == "lockscreen":
        center(d, 330, "Thứ Sáu, 01/01/2027", f_sm, (255, 238, 222))
        center(d, 414, "09:41", ImageFont.truetype(BOLD, 238), (255, 255, 255))
        _lotus(d, 540, 880, 1.05)
        center(d, 1330, "MTZVN 2027", f_med, (255, 216, 112))
        center(d, 1442, "Việt hoá chuẩn Việt Nam · Đinh Mùi", f_sm, (255, 242, 228))
        center(d, 1542, "Tết Nguyên đán: 06/02/2027", f_xs, (255, 224, 192))
        center(d, 2160, "Vuốt lên để mở khoá", f_xs, (255, 232, 218))
    else:
        _lotus(d, 540, 700, 0.72)
        center(d, 838, "2027", f_big, (255, 216, 112))
        center(d, 1146, "ĐINH MÙI", f_med, (255, 255, 255))
        center(d, 1326, "MTZVN 2027", f_med, (255, 238, 224))
        center(d, 1438, "Việt hoá chuẩn Việt Nam", f_sm, (255, 242, 228))
        center(d, 1538, "Ngày dd/MM/yyyy · Âm lịch Việt Nam", f_xs, (255, 224, 192))
        chips = ["Cài đặt", "Bảo mật", "Trạng thái", "Tin nhắn", "Chủ đề", "Lịch"]
        y = 1706
        for i in range(0, 6, 3):
            x = 90
            for c in chips[i:i+3]:
                d.rounded_rectangle([x, y, x+280, y+84], 42, fill=(255, 255, 255, 40), outline=(255, 215, 130, 110))
                tw = d.textlength(c, font=f_xs)
                d.text((x+(280-tw)/2, y+18), c, font=f_xs, fill=(255, 246, 236))
                x += 310
            y += 120
    buf = io.BytesIO()
    img.save(buf, "JPEG", quality=92)
    return buf.getvalue()

def main():
    zin = zipfile.ZipFile(SRC)
    previews = {
        "preview/preview_launcher_0.jpg": preview("cover"),
        "preview/preview_launcher_1.jpg": preview("lockscreen"),
        "preview/preview_launcher_2.jpg": preview("cover"),
        "preview/preview_launcher_3.jpg": preview("lockscreen"),
        "preview/preview_lockscreen_0.jpg": preview("lockscreen"),
    }
    with zipfile.ZipFile(DST, "w", zipfile.ZIP_DEFLATED) as zout:
        seen = set()
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename in previews:
                data = previews[item.filename]
            elif item.filename == "description.xml":
                pass  # giữ nguyên byte description.xml của MTZVN cũ
            elif item.filename == "clock_2x4":
                zz = zipfile.ZipFile(io.BytesIO(data))
                buf = io.BytesIO()
                with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as zo:
                    for zi in zz.infolist():
                        zo.writestr(zi, patch_clock(zz.read(zi.filename).decode()).encode())
                data = buf.getvalue()
            else:
                # module zip: patch theme_values.xml (light + nightmode)
                try:
                    zz = zipfile.ZipFile(io.BytesIO(data))
                    if any(n.endswith("theme_values.xml") for n in zz.namelist()):
                        # Chỉ đóng gói lại module thật sự đổi; module nguyên vẹn giữ
                        # đúng byte gốc của MTZVN cũ (tránh Themes xác thực lại).
                        changed = {}
                        for zi in zz.infolist():
                            if zi.filename.endswith("theme_values.xml"):
                                t = patch_xml(zi.filename, zz.read(zi.filename).decode())
                                if item.filename == "com.miui.gallery":
                                    t = patch_gallery(t)
                                if t.encode() != zz.read(zi.filename):
                                    changed[zi.filename] = t.encode()
                        if changed:
                            buf = io.BytesIO()
                            with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as zo:
                                for zi in zz.infolist():
                                    zo.writestr(zi, changed.get(zi.filename, zz.read(zi.filename)))
                            data = buf.getvalue()
                except zipfile.BadZipFile:
                    pass
            zout.writestr(item, data)
            seen.add(item.filename)
        for name, data in previews.items():
            if name not in seen:
                zout.writestr(name, data)
    print(DST, DST.stat().st_size)

if __name__ == "__main__":
    main()
