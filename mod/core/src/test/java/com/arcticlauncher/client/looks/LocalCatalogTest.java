package com.arcticlauncher.client.looks;

import com.arcticlauncher.client.Platform;
import com.arcticlauncher.client.config.ClientConfig;
import com.google.gson.*;
import com.sun.net.httpserver.HttpServer;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import static org.junit.jupiter.api.Assertions.*;

final class LocalCatalogTest {
    @TempDir Path directory;
    private final Gson gson = new Gson();

    @Test void everyBundledModelTextureAndEmoteIsValid() throws Exception {
        JsonObject catalog = gson.fromJson(new String(LocalCatalog.catalog(), StandardCharsets.UTF_8), JsonObject.class);
        assertEquals(0, catalog.getAsJsonArray("cosmetics").size());
        for (JsonElement e : catalog.getAsJsonArray("cosmetics")) {
            JsonObject item = e.getAsJsonObject();
            byte[] model = LocalCatalog.asset(item.get("model").getAsString());
            Geometry geometry = Geometry.parse(gson.fromJson(new String(model, StandardCharsets.UTF_8), JsonElement.class));
            assertFalse(geometry.bones.isEmpty());
            byte[] png = LocalCatalog.asset(item.get("texture").getAsString());
            assertArrayEquals(new int[] {64, 64}, Looks.pngSize(png));
        }
        assertEquals(0, catalog.getAsJsonArray("emotes").size());
        for (JsonElement e : catalog.getAsJsonArray("emotes")) {
            byte[] data = LocalCatalog.asset(e.getAsJsonObject().get("animation").getAsString());
            assertTrue(Animation.parse(gson.fromJson(new String(data, StandardCharsets.UTF_8), JsonElement.class)).length > 0);
        }
        assertThrows(java.io.IOException.class, () -> LocalCatalog.asset("../unsafe"));
    }

    @Test void localItemsOnlyForSelfAndNoHostedRequests() throws Exception {
        String prior = System.getProperty("morrow.localLook");
        Path path = directory.resolve("look.json");
        Files.write(path, "{\"cosmetics\":[\"dawn_halo\"]}".getBytes(StandardCharsets.UTF_8));
        System.setProperty("morrow.localLook", path.toString());
        UUID own = UUID.randomUUID(), remote = UUID.randomUUID();
        AtomicInteger requests = new AtomicInteger();
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/", ex -> { requests.incrementAndGet(); ex.sendResponseHeaders(404, -1); ex.close(); });
        server.start();
        Platform platform = (Platform) Proxy.newProxyInstance(Platform.class.getClassLoader(), new Class<?>[] {Platform.class}, (p,m,a) -> {
            if (m.getName().equals("playerId") || m.getName().equals("worldPlayerId")) return own;
            if (m.getReturnType() == boolean.class) return false;
            if (m.getReturnType() == int.class) return 0;
            if (m.getReturnType() == float.class) return 0f;
            if (m.getReturnType() == long.class) return 0L;
            if (m.getReturnType() == double.class) return 0d;
            return null;
        });
        Looks looks = new Looks(platform, new ClientConfig(), "http://127.0.0.1:" + server.getAddress().getPort(), "must-not-use-token");
        try {
            looks.start();
            for (int i=0; i<100 && looks.lookFor(own)==null; i++) Thread.sleep(10);
            assertNotNull(looks.lookFor(own));
            assertTrue(looks.lookFor(own).cosmetics.isEmpty());
            assertNull(looks.lookFor(remote, "other"));
            assertNull(looks.token());
            looks.expect(Arrays.asList(own, remote));
            looks.expectSlow(Arrays.asList(remote));
            looks.checkInNow();
            assertFalse(looks.texture("0000000000000000000000000000000000000000"));
            looks.cosmetics().prefetch();
            for (int i=0; i<100 && !looks.cosmetics().loaded(); i++) Thread.sleep(10);
            assertTrue(looks.cosmetics().loaded());
            assertTrue(looks.cosmetics().items().isEmpty());
            assertTrue(looks.cosmetics().emotes().isEmpty());
            looks.apply(LookEdit.cosmetics(Collections.singletonList("trail_pack")));
            Thread.sleep(200);
            assertTrue(LocalLook.read(path).cosmetics.isEmpty());
            assertThrows(Http.Unreachable.class, () -> Http.checkReachable(new java.net.URL("https://cosmetics.arcticlauncher.com/v1/look"), System.currentTimeMillis()));
            assertEquals(0, requests.get());
        } finally {
            for (String name : new String[] {"worker","lookupWorker","textureWorker"}) {
                Field f = Looks.class.getDeclaredField(name); f.setAccessible(true);
                ((ExecutorService)f.get(looks)).shutdownNow();
            }
            Field d = Cosmetics.class.getDeclaredField("downloads"); d.setAccessible(true);
            ((ExecutorService)d.get(looks.cosmetics())).shutdownNow();
            server.stop(0);
            if (prior == null) System.clearProperty("morrow.localLook"); else System.setProperty("morrow.localLook", prior);
        }
    }
}