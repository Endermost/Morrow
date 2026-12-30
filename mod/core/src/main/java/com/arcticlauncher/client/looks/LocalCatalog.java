package com.arcticlauncher.client.looks;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/** Immutable original assets bundled in the mod jar; never cached or fetched from the network. */
final class LocalCatalog {
    private static final String ROOT = "/assets/arctic/morrow-cosmetics/";
    private static final int MAX = 2 * 1024 * 1024;
    private LocalCatalog() {}
    static boolean active() {
        String path = System.getProperty("morrow.localLook");
        return path != null && !path.isEmpty();
    }
    static byte[] catalog() throws IOException { return read("catalog.json"); }
    static byte[] asset(String hash) throws IOException {
        if (!Looks.isHash(hash)) throw new IOException("Invalid local asset hash");
        byte[] result = read("assets/" + hash);
        if (!hash.equals(AssetCache.sha1(result))) throw new IOException("Local asset hash mismatch");
        return result;
    }
    private static byte[] read(String name) throws IOException {
        try (InputStream in = LocalCatalog.class.getResourceAsStream(ROOT + name)) {
            if (in == null) throw new IOException("Missing local cosmetic resource: " + name);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int n;
            while ((n = in.read(buffer)) >= 0) {
                if (out.size() + n > MAX) throw new IOException("Local cosmetic resource too large");
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        }
    }
}