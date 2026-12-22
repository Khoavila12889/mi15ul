import android.content.Context;
import android.content.pm.*;
import android.graphics.*;
import android.graphics.drawable.Drawable;
import java.io.*;

// Build with javac --release 8 -cp <sdk>/platforms/android-34/android.jar AppIcons.java
// then d8 --output app-icons.jar AppIcons.class
public class AppIcons {
    public static void main(String[] args) throws Exception {
        android.os.Looper.prepareMainLooper();
        Class<?> thread = Class.forName("android.app.ActivityThread");
        Object at = thread.getMethod("systemMain").invoke(null);
        Context context = (Context) thread.getMethod("getSystemContext").invoke(at);
        PackageManager pm = context.getPackageManager();
        DataOutputStream out = new DataOutputStream(new BufferedOutputStream(System.out));
        Bitmap bitmap = Bitmap.createBitmap(40, 40, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(bitmap);
        int[] pixels = new int[1600];
        for (ApplicationInfo app : pm.getInstalledApplications(PackageManager.MATCH_DISABLED_COMPONENTS)) {
            try {
                byte[] name = app.loadLabel(pm).toString().getBytes("UTF-8");
                byte[] id = app.packageName.getBytes("UTF-8");
                if (name.length > 1024 || id.length > 512) continue;
                bitmap.eraseColor(0);
                if (app.icon != 0) {
                    try {
                        Drawable icon = app.loadIcon(pm);
                        icon.setBounds(0, 0, 40, 40);
                        icon.draw(canvas);
                    } catch (RuntimeException unavailable) {
                        bitmap.eraseColor(0);
                    }
                }
                bitmap.getPixels(pixels, 0, 40, 0, 0, 40, 40);
                out.writeShort(id.length);
                out.write(id);
                out.writeShort(name.length);
                out.write(name);
                for (int pixel : pixels) out.writeInt(Integer.rotateLeft(pixel, 8));
            } catch (RuntimeException ignored) {
                // Broken resources in one package should not hide other apps.
            }
        }
        out.flush();
        System.exit(0);
    }
}
