// Shared original on-device cosmetic assets, compiled into both launcher and game client.
pub(super) const CATALOG: &[u8] = include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/catalog.json");
pub(super) fn asset(hash: &str) -> Option<&'static [u8]> {
    match hash {
        "0694e77410a0395c6fd534e7dca92835e9f89603" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/0694e77410a0395c6fd534e7dca92835e9f89603")),
        "078b4c848597226a0b2019d28f438c2cca442867" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/078b4c848597226a0b2019d28f438c2cca442867")),
        "1fc96921c3eb48b63af9f3005b1e8ce4396aaad1" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/1fc96921c3eb48b63af9f3005b1e8ce4396aaad1")),
        "380c4a5e2589bcda80bdd099fc320e42871b6cd9" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/380c4a5e2589bcda80bdd099fc320e42871b6cd9")),
        "3df6fc2d31608b7c3385cb37fd939ff0c80285b5" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/3df6fc2d31608b7c3385cb37fd939ff0c80285b5")),
        "3f306996afc6a1f614c6556f749db4a5e886d53f" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/3f306996afc6a1f614c6556f749db4a5e886d53f")),
        "4ef7adc1526548b41f4de096ceccd84e4627a369" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/4ef7adc1526548b41f4de096ceccd84e4627a369")),
        "6a119de1a523f4b26840e73d1ba7788d6fae7230" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/6a119de1a523f4b26840e73d1ba7788d6fae7230")),
        "9185773c037e37a29a54688146e26433c3652514" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/9185773c037e37a29a54688146e26433c3652514")),
        "9ecad38ecb9c730786e6b9693291d5f9770ca514" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/9ecad38ecb9c730786e6b9693291d5f9770ca514")),
        "dcd19ac54eca8341af5b1bd3e937b9b03e4bf897" => Some(include_bytes!("../../../../../mod/core/src/main/resources/assets/arctic/morrow-cosmetics/assets/dcd19ac54eca8341af5b1bd3e937b9b03e4bf897")),
        _ => None,
    }
}
