package com.arcticlauncher.client.looks;

import com.google.gson.JsonObject;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Base64;
import java.util.concurrent.atomic.AtomicInteger;
import javax.imageio.ImageIO;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import static org.junit.jupiter.api.Assertions.*;

final class LocalLookTest {
    @TempDir Path directory;
    byte[] png(int w, int h) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ImageIO.write(new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB), "png", out);
        return out.toByteArray();
    }
    @Test void missingSelectionIsEmpty() throws Exception {
        LocalLook look = LocalLook.read(directory.resolve("missing.json"));
        assertNull(look.skin);
        assertNull(look.cape);
    }
    @Test void rendersOnlyChosenLocalImages() throws Exception {
        JsonObject json = new JsonObject();
        byte[] skin = png(64,64), cape = png(64,64); // two 64x32 cape frames
        json.addProperty("skin_png", Base64.getEncoder().encodeToString(skin));
        json.addProperty("cape_png", Base64.getEncoder().encodeToString(cape));
        json.addProperty("slim", true);
        Path file = directory.resolve("look.json");
        Files.write(file, json.toString().getBytes(StandardCharsets.UTF_8));
        LocalLook selected = LocalLook.read(file);
        AtomicInteger registrations = new AtomicInteger();
        Look look = selected.render(new LocalLook.PlatformTextures() {
            public void skin(String hash, byte[] bytes) { assertArrayEquals(skin, bytes); registrations.incrementAndGet(); }
            public void cape(String hash, byte[] bytes) { assertArrayEquals(cape, bytes); registrations.incrementAndGet(); }
        }, 1L);
        assertEquals(2, registrations.get());
        assertTrue(look.slim);
        assertFalse(look.arctic);
        assertEquals(AssetCache.sha1(skin), look.skin);
        assertEquals(AssetCache.sha1(cape), look.cape);
    }
    @Test void rejectsMalformedOrWrongSizedPng() throws Exception {
        JsonObject json = new JsonObject();
        json.addProperty("skin_png", Base64.getEncoder().encodeToString(png(32,32)));
        Path file = directory.resolve("look.json");
        Files.write(file, json.toString().getBytes(StandardCharsets.UTF_8));
        assertThrows(java.io.IOException.class, () -> LocalLook.read(file));
    }
}