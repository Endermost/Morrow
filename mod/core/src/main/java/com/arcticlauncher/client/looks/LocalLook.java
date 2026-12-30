package com.arcticlauncher.client.looks;

import com.google.gson.Gson;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Base64;
import java.util.Collections;

/** Reads only the selected local profile appearance. Never makes an HTTP request. */
final class LocalLook {
    static final int MAX_FILE = 5 * 1024 * 1024;
    private static final int MAX_SKIN = 1024 * 1024;
    private static final int MAX_CAPE = 2 * 1024 * 1024;
    private static final Gson GSON = new Gson();
    final byte[] skin, cape;
    final boolean slim;
    final java.util.List<String> cosmetics;

    LocalLook(byte[] skin, boolean slim, byte[] cape) {
        this(skin, slim, cape, Collections.<String>emptyList());
    }
    LocalLook(byte[] skin, boolean slim, byte[] cape, java.util.List<String> cosmetics) {
        this.cosmetics = Collections.emptyList();
        this.skin = skin;
        this.slim = slim;
        this.cape = cape;
    }

    static LocalLook read(Path path) throws IOException {
        if (!Files.isRegularFile(path)) return new LocalLook(null, false, null);
        try (InputStream in = Files.newInputStream(path); ByteArrayOutputStream bytes = new ByteArrayOutputStream()) {
            byte[] buffer = new byte[8192];
            int n;
            while ((n = in.read(buffer)) >= 0) {
                if (bytes.size() + n > MAX_FILE) throw new IOException("Local look too large");
                bytes.write(buffer, 0, n);
            }
            JsonObject json = GSON.fromJson(new String(bytes.toByteArray(), StandardCharsets.UTF_8), JsonObject.class);
            if (json == null) throw new IOException("Invalid local look");
            JsonElement slim = json.get("slim");
            return new LocalLook(image(json.get("skin_png"), false), slim != null && !slim.isJsonNull() && slim.getAsBoolean(),
                    image(json.get("cape_png"), true));
        } catch (RuntimeException e) {
            throw new IOException("Invalid local look", e);
        }
    }

    private static java.util.List<String> items(JsonElement value) throws IOException {
        java.util.List<String> out = new java.util.ArrayList<String>();
        if (value == null || value.isJsonNull()) return out;
        if (!value.isJsonArray() || value.getAsJsonArray().size() > 8) throw new IOException("Invalid local cosmetics");
        for (JsonElement e : value.getAsJsonArray()) {
            String id = e.getAsString();
            if (!id.matches("[a-zA-Z0-9_-]{1,32}")) throw new IOException("Invalid local cosmetic id");
            if (!out.contains(id)) out.add(id);
        }
        return out;
    }

    private static byte[] image(JsonElement item, boolean cape) throws IOException {
        if (item == null || item.isJsonNull()) return null;
        String encoded = item.getAsString();
        int max = cape ? MAX_CAPE : MAX_SKIN;
        if (encoded.length() > max * 4 / 3 + 4) throw new IOException("Local image too large");
        byte[] raw = Base64.getDecoder().decode(encoded);
        if (raw.length < 24 || raw.length > max) throw new IOException("Invalid local image");
        byte[] sig = {(byte)137,80,78,71,13,10,26,10};
        for (int i = 0; i < sig.length; i++) if (raw[i] != sig[i]) throw new IOException("Not a PNG");
        if (raw[12] != 'I' || raw[13] != 'H' || raw[14] != 'D' || raw[15] != 'R') throw new IOException("Invalid PNG header");
        ByteBuffer b = ByteBuffer.wrap(raw);
        int w = b.getInt(16), h = b.getInt(20);
        if (cape ? Looks.capeFrames(w, h) == 0 :
            !((w == 64 || w == 128 || w == 256 || w == 512) && (h == w || h == w / 2))) {
            throw new IOException("Invalid local image dimensions");
        }
        return raw;
    }

    void save(Path path) throws IOException {
        JsonObject json = new JsonObject();
        if (skin != null) {
            String encoded = Base64.getEncoder().encodeToString(skin);
            image(new com.google.gson.JsonPrimitive(encoded), false);
            json.addProperty("skin_png", encoded);
        }
        json.addProperty("slim", slim);
        if (cape != null) {
            String encoded = Base64.getEncoder().encodeToString(cape);
            image(new com.google.gson.JsonPrimitive(encoded), true);
            json.addProperty("cape_png", encoded);
        }
        com.google.gson.JsonArray items = new com.google.gson.JsonArray();
        for (String id : cosmetics) items.add(new com.google.gson.JsonPrimitive(id));
        items(items);
        json.add("cosmetics", items);
        byte[] data = GSON.toJson(json).getBytes(StandardCharsets.UTF_8);
        if (data.length > MAX_FILE) throw new IOException("Local look too large");
        Path parent = path.toAbsolutePath().getParent();
        Files.createDirectories(parent);
        Path temp = Files.createTempFile(parent, "look-", ".pending");
        try {
            Files.write(temp, data);
            try { Files.move(temp, path, java.nio.file.StandardCopyOption.ATOMIC_MOVE, java.nio.file.StandardCopyOption.REPLACE_EXISTING); }
            catch (java.nio.file.AtomicMoveNotSupportedException e) { Files.move(temp, path, java.nio.file.StandardCopyOption.REPLACE_EXISTING); }
        } finally {
            Files.deleteIfExists(temp);
        }
    }

    Look render(PlatformTextures textures, long now) {
        String skinHash = skin == null ? null : AssetCache.sha1(skin);
        String capeHash = cape == null ? null : AssetCache.sha1(cape);
        if (skinHash != null) textures.skin(skinHash, skin);
        if (capeHash != null) textures.cape(capeHash, cape);
        return new Look(skinHash, skinHash != null && slim, capeHash, cosmetics, false, now);
    }

    interface PlatformTextures {
        void skin(String hash, byte[] png);
        void cape(String hash, byte[] png);
    }
}