package com.arcticlauncher.client.looks;

import static org.junit.jupiter.api.Assertions.*;
import com.arcticlauncher.client.Platform;
import com.arcticlauncher.client.ArcticClient;
import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.lang.reflect.Method;
import java.util.Base64;
import javax.imageio.ImageIO;
import com.arcticlauncher.client.config.ClientConfig;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.util.Collections;
import java.util.Map;
import java.util.UUID;
import org.junit.jupiter.api.Test;

class LocalLookTest {
	private static final LauncherSkins.Skin SKIN = new LauncherSkins.Skin("fixture", "Sample", true, "skin");

	@Test
	void aLocalLookNeedsNoRemoteAppearanceOrBadge() {
		Look look = Looks.overlayLocal(null, SKIN, "cape", 1);
		assertEquals("skin", look.skin);
		assertTrue(look.slim);
		assertEquals("cape", look.cape);
		assertFalse(look.arctic);
		assertNull(Looks.overlayLocal(null, null, null, 1));
	}

	@Test
	@SuppressWarnings("unchecked")
	void overridesRespectPrivacyAndNeverMutateOtherPlayersOrThePublishedLook() throws Exception {
		UUID me = UUID.randomUUID();
		UUID other = UUID.randomUUID();
		Platform platform = (Platform) Proxy.newProxyInstance(Platform.class.getClassLoader(),
				new Class<?>[] {Platform.class}, (proxy, method, args) -> {
					if (method.getName().equals("playerId") || method.getName().equals("worldPlayerId")) return me;
					if (method.getReturnType() == boolean.class) return false;
					if (method.getReturnType() == int.class) return 0;
					return null;
				});
		ClientConfig config = new ClientConfig();
		Looks looks = new Looks(platform, config, "", null);
		Field field = Looks.class.getDeclaredField("players");
		field.setAccessible(true);
		Map<UUID, Look> cache = (Map<UUID, Look>) field.get(looks);
		Look base = new Look("original", false, "originalCape", Collections.singletonList("hat"),
				true, System.currentTimeMillis());
		cache.put(me, base);
		cache.put(other, base);
		looks.localSkin(SKIN);
		assertEquals("originalCape", looks.lookFor(me).cape);
		looks.localCape("cape");
		assertEquals("skin", looks.lookFor(me).skin);
		assertEquals("cape", looks.lookFor(me).cape);
		assertSame(base.cosmetics, looks.lookFor(me).cosmetics);
		assertSame(base, looks.lookFor(other));
		assertSame(base, cache.get(me));
		config.streamerMode = true;
		assertNull(looks.lookFor(me));
		config.streamerMode = false;
		config.showCosmetics = false;
		assertNull(looks.lookFor(me));
		config.showCosmetics = true;
		looks.localSkin(null);
		assertEquals("original", looks.lookFor(me).skin);
		looks.localCape(null);
		assertSame(base, looks.lookFor(me));
	}

	private static String fixture(int color) throws Exception {
		BufferedImage image = new BufferedImage(64, 32, BufferedImage.TYPE_INT_ARGB);
		image.setRGB(1, 1, color);
		ByteArrayOutputStream out = new ByteArrayOutputStream();
		ImageIO.write(image, "png", out);
		return Base64.getEncoder().encodeToString(out.toByteArray());
	}

	@Test
	void libraryRefreshAppliesMarkedPngFilesAndClearsOnReset() throws Exception {
		Platform platform = (Platform) Proxy.newProxyInstance(Platform.class.getClassLoader(),
				new Class<?>[] {Platform.class}, (proxy, method, args) -> null);
		Looks looks = new Looks(platform, new ClientConfig(), "", null);
		LauncherSkins library = new LauncherSkins(platform, 0, null);
		Field singleton = ArcticClient.class.getDeclaredField("looks");
		singleton.setAccessible(true);
		Object previous = singleton.get(null);
		try {
			singleton.set(null, looks);
			String hash = "1234567890123456789012345678901234567890";
			for (String kind : new String[] {"Skin", "Cape"}) {
				boolean cape = kind.equals("Cape");
				Method parse = LauncherSkins.class.getDeclaredMethod(cape ? "parseCapes" : "parse", JsonElement.class);
				parse.setAccessible(true);
				Field field = Looks.class.getDeclaredField("local" + kind);
				field.setAccessible(true);
				String row = cape ? "\"hash\":\"" + hash + "\"" : "\"id\":\"sample\",\"name\":\"Sample\",\"slim\":true";
				row += ",\"png\":\"" + fixture(cape ? 0xff123456 : 0xff654321) + "\"";
				parse.invoke(library, new JsonParser().parse("[{" + row + ",\"local\":true}]"));
				if (cape) {
					assertEquals(hash, field.get(looks));
					assertTrue(looks.isReady(hash));
				} else {
					LauncherSkins.Skin selected = (LauncherSkins.Skin) field.get(looks);
					assertTrue(selected.slim);
					assertTrue(looks.isReady(selected.texture));
				}
				parse.invoke(library, new JsonParser().parse("[{" + row + "}]"));
				assertNull(field.get(looks));
			}
		} finally {
			singleton.set(null, previous);
		}
	}
}
