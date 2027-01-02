//! The languages TinyASR can write down, and the files that do it. Several often share one.

/// Where the files are, at the version their sizes and hashes below are of.
pub const SOURCE: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/688bb321efd4609a4ff1378647faba0a6ce4e48e/models";

/// The one with English. It comes with Nanocrew's image, so nobody adds or removes it.
pub const BUILT_IN: &str = "en-ru-uk";

/// One file, and all the languages in it.
#[derive(Debug)]
pub struct Pack {
    /// As the file is named, without its ending.
    pub name: &'static str,
    /// How much is downloaded, and how large it is unpacked.
    pub packed_bytes: u64,
    pub bytes: u64,
    /// Of what's downloaded.
    pub sha256: &'static str,
    pub languages: &'static [Language],
}

#[derive(Debug)]
pub struct Language {
    /// As tinylid names it, which tells languages apart.
    pub code: &'static str,
    /// As the pack names it. Where it can write one in several ways, it's the most common.
    pub in_pack: &'static str,
    pub name: &'static str,
}

impl Pack {
    pub fn named(name: &str) -> Option<&'static Self> {
        PACKS.iter().find(|pack| pack.name == name)
    }

    /// The one that writes this language, by tinylid's name for it.
    pub fn with(code: &str) -> Option<(&'static Self, &'static Language)> {
        PACKS.iter().find_map(|pack| {
            let language = pack.languages.iter().find(|language| language.code == code)?;

            Some((pack, language))
        })
    }

    pub fn is_built_in(&self) -> bool {
        self.name == BUILT_IN
    }

    /// Its file, once it's unpacked. A newer version has another name, so the two never mix.
    pub fn file_name(&self) -> String {
        format!("{}-{}.tzf", self.name, &self.sha256[..12])
    }

    pub fn address(&self) -> String {
        format!("{SOURCE}/{}.tzf.gz", self.name)
    }
}

/// What to call a language that tinylid hears, also one that no pack can write.
pub fn name_of(code: &str) -> Option<&'static str> {
    match code {
        "ca" => Some("Catalan"),
        "ne" => Some("Nepali"),
        "sw" => Some("Swahili"),
        "tl" => Some("Filipino"),
        _ => Pack::with(code).map(|(_, language)| language.name),
    }
}

pub const PACKS: &[Pack] = &[
    Pack {
        name: "en-ru-uk",
        packed_bytes: 33_400_935,
        bytes: 38_257_705,
        sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        languages: &[
            Language {
                code: "en",
                in_pack: "en",
                name: "English",
            },
            Language {
                code: "ru",
                in_pack: "ru",
                name: "Russian",
            },
            Language {
                code: "uk",
                in_pack: "uk",
                name: "Ukrainian",
            },
        ],
    },
    Pack {
        name: "am",
        packed_bytes: 36_730_123,
        bytes: 41_182_851,
        sha256: "51a75b6df8bdc1b1d220015c5a9849499dfe63b8e1c59b7e9d4fa5777f6bb827",
        languages: &[Language {
            code: "am",
            in_pack: "am",
            name: "Amharic",
        }],
    },
    Pack {
        name: "ar",
        packed_bytes: 31_288_180,
        bytes: 47_732_701,
        sha256: "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3",
        languages: &[Language {
            code: "ar",
            in_pack: "ar",
            name: "Arabic",
        }],
    },
    Pack {
        name: "be",
        packed_bytes: 36_771_925,
        bytes: 41_182_431,
        sha256: "550c75a2e67f7d9a8f9a294a30d174ea3d4e6823035ce7905581f034c406f744",
        languages: &[Language {
            code: "be",
            in_pack: "be",
            name: "Belarusian",
        }],
    },
    Pack {
        name: "bg-sr-hr-bs-sl-mk",
        packed_bytes: 36_792_910,
        bytes: 41_178_617,
        sha256: "5a0818f88129b4ca15a6e5684901329a056661d9b8b8025d69ac8bb242d9d189",
        languages: &[
            Language {
                code: "bg",
                in_pack: "bg",
                name: "Bulgarian",
            },
            Language {
                code: "sr",
                in_pack: "sr",
                name: "Serbian",
            },
            Language {
                code: "hr",
                in_pack: "hr",
                name: "Croatian",
            },
            Language {
                code: "bs",
                in_pack: "bs",
                name: "Bosnian",
            },
            Language {
                code: "sl",
                in_pack: "sl",
                name: "Slovenian",
            },
            Language {
                code: "mk",
                in_pack: "mk",
                name: "Macedonian",
            },
        ],
    },
    Pack {
        name: "bn",
        packed_bytes: 35_834_382,
        bytes: 40_115_488,
        sha256: "acf676cdf33b97072f83224a5af7af105f1a4d86d7e448b6a4afc5d387cba791",
        languages: &[Language {
            code: "bn",
            in_pack: "bn",
            name: "Bengali",
        }],
    },
    Pack {
        name: "el",
        packed_bytes: 35_845_004,
        bytes: 40_113_843,
        sha256: "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361",
        languages: &[Language {
            code: "el",
            in_pack: "el",
            name: "Greek",
        }],
    },
    Pack {
        name: "en-es-it-pt",
        packed_bytes: 32_201_841,
        bytes: 36_923_569,
        sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
        languages: &[
            Language {
                code: "es",
                in_pack: "es",
                name: "Spanish",
            },
            Language {
                code: "it",
                in_pack: "it",
                name: "Italian",
            },
            Language {
                code: "pt",
                in_pack: "pt",
                name: "Portuguese",
            },
        ],
    },
    Pack {
        name: "en-km",
        packed_bytes: 30_127_841,
        bytes: 34_618_350,
        sha256: "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590",
        languages: &[Language {
            code: "km",
            in_pack: "km",
            name: "Khmer",
        }],
    },
    Pack {
        name: "fa",
        packed_bytes: 35_815_690,
        bytes: 40_114_515,
        sha256: "88dce8f9af55e337f325834222808017fe5764a35e5a8ac52375b4779808e71f",
        languages: &[Language {
            code: "fa",
            in_pack: "fa",
            name: "Persian",
        }],
    },
    Pack {
        name: "fr-de",
        packed_bytes: 32_274_593,
        bytes: 37_013_290,
        sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
        languages: &[
            Language {
                code: "fr",
                in_pack: "fr",
                name: "French",
            },
            Language {
                code: "de",
                in_pack: "de",
                name: "German",
            },
        ],
    },
    Pack {
        name: "gu-bn-pa-si-or-as",
        packed_bytes: 38_290_793,
        bytes: 42_788_832,
        sha256: "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d",
        languages: &[
            Language {
                code: "gu",
                in_pack: "gu",
                name: "Gujarati",
            },
            Language {
                code: "pa",
                in_pack: "pa",
                name: "Punjabi",
            },
            Language {
                code: "si",
                in_pack: "si",
                name: "Sinhala",
            },
            Language {
                code: "or",
                in_pack: "or",
                name: "Odia",
            },
            Language {
                code: "as",
                in_pack: "as",
                name: "Assamese",
            },
        ],
    },
    Pack {
        name: "he",
        packed_bytes: 37_799_563,
        bytes: 42_249_722,
        sha256: "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365",
        languages: &[Language {
            code: "he",
            in_pack: "he",
            name: "Hebrew",
        }],
    },
    Pack {
        name: "hi-mr-ur",
        packed_bytes: 31_845_582,
        bytes: 42_916_681,
        sha256: "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed",
        languages: &[
            Language {
                code: "hi",
                in_pack: "hi",
                name: "Hindi",
            },
            Language {
                code: "mr",
                in_pack: "mr",
                name: "Marathi",
            },
            Language {
                code: "ur",
                in_pack: "ur",
                name: "Urdu",
            },
        ],
    },
    Pack {
        name: "hu-fi-et",
        packed_bytes: 37_774_766,
        bytes: 42_240_304,
        sha256: "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353",
        languages: &[
            Language {
                code: "hu",
                in_pack: "hu",
                name: "Hungarian",
            },
            Language {
                code: "fi",
                in_pack: "fi",
                name: "Finnish",
            },
            Language {
                code: "et",
                in_pack: "et",
                name: "Estonian",
            },
        ],
    },
    Pack {
        name: "id-ms",
        packed_bytes: 31_307_736,
        bytes: 37_020_915,
        sha256: "5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac",
        languages: &[
            Language {
                code: "id",
                in_pack: "id",
                name: "Indonesian",
            },
            Language {
                code: "ms",
                in_pack: "ms",
                name: "Malay",
            },
        ],
    },
    Pack {
        name: "ja",
        packed_bytes: 38_764_152,
        bytes: 43_302_166,
        sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7",
        languages: &[Language {
            code: "ja",
            in_pack: "ja",
            name: "Japanese",
        }],
    },
    Pack {
        name: "ka-hy",
        packed_bytes: 36_813_389,
        bytes: 41_183_471,
        sha256: "28977ea8f4dae34968e1bc8f717dc8c34773fdbad97e5991c4fa369e22e5d73b",
        languages: &[
            Language {
                code: "ka",
                in_pack: "ka",
                name: "Georgian",
            },
            Language {
                code: "hy",
                in_pack: "hy",
                name: "Armenian",
            },
        ],
    },
    Pack {
        name: "kk-ky",
        packed_bytes: 37_766_858,
        bytes: 42_249_763,
        sha256: "9af0bc3bb49824d7c5e02a9f81118b19d5d8984af75479a8ab18e8e0ccc7bd12",
        languages: &[
            Language {
                code: "kk",
                in_pack: "kk",
                name: "Kazakh",
            },
            Language {
                code: "ky",
                in_pack: "ky",
                name: "Kyrgyz",
            },
        ],
    },
    Pack {
        name: "ko",
        packed_bytes: 37_771_646,
        bytes: 42_241_406,
        sha256: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
        languages: &[Language {
            code: "ko",
            in_pack: "ko",
            name: "Korean",
        }],
    },
    Pack {
        name: "ku",
        packed_bytes: 36_787_158,
        bytes: 41_178_347,
        sha256: "142e1985f19571e75761fecd7d40d27d67f6c21090e4245cdebbb28205b08ae8",
        languages: &[
            Language {
                code: "ku-Kurmanji",
                in_pack: "ku-Kurmanji",
                name: "Kurdish (Kurmanji)",
            },
            Language {
                code: "ku-Sorani",
                in_pack: "ku-Sorani",
                name: "Kurdish (Sorani)",
            },
        ],
    },
    Pack {
        name: "lt-lv",
        packed_bytes: 36_807_639,
        bytes: 41_175_992,
        sha256: "908d833e27a77289c20ff114b9567e45836d33eb7b79af037df649906b7d6991",
        languages: &[
            Language {
                code: "lt",
                in_pack: "lt",
                name: "Lithuanian",
            },
            Language {
                code: "lv",
                in_pack: "lv",
                name: "Latvian",
            },
        ],
    },
    Pack {
        name: "mn",
        packed_bytes: 36_715_471,
        bytes: 41_184_009,
        sha256: "4ad0c074a4996f2e7de27a96504b5967fb53dc218b1c701c7c7b34d87f50f295",
        languages: &[Language {
            code: "mn",
            in_pack: "mn",
            name: "Mongolian",
        }],
    },
    Pack {
        name: "my",
        packed_bytes: 35_838_550,
        bytes: 40_117_529,
        sha256: "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce",
        languages: &[Language {
            code: "my",
            in_pack: "my",
            name: "Burmese",
        }],
    },
    Pack {
        name: "nl-sv-no-da-is-af",
        packed_bytes: 38_278_216,
        bytes: 42_774_575,
        sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234",
        languages: &[
            Language {
                code: "nl",
                in_pack: "nl",
                name: "Dutch",
            },
            Language {
                code: "sv",
                in_pack: "sv",
                name: "Swedish",
            },
            Language {
                code: "no",
                in_pack: "no-Bokmål",
                name: "Norwegian",
            },
            Language {
                code: "da",
                in_pack: "da",
                name: "Danish",
            },
            Language {
                code: "is",
                in_pack: "is",
                name: "Icelandic",
            },
            Language {
                code: "af",
                in_pack: "af",
                name: "Afrikaans",
            },
        ],
    },
    Pack {
        name: "pl-cs-sk",
        packed_bytes: 31_813_763,
        bytes: 39_697_123,
        sha256: "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd",
        languages: &[
            Language {
                code: "pl",
                in_pack: "pl",
                name: "Polish",
            },
            Language {
                code: "cs",
                in_pack: "cs",
                name: "Czech",
            },
            Language {
                code: "sk",
                in_pack: "sk",
                name: "Slovak",
            },
        ],
    },
    Pack {
        name: "ro-sq",
        packed_bytes: 36_809_390,
        bytes: 41_175_750,
        sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91",
        languages: &[
            Language {
                code: "ro",
                in_pack: "ro",
                name: "Romanian",
            },
            Language {
                code: "sq",
                in_pack: "sq",
                name: "Albanian",
            },
        ],
    },
    Pack {
        name: "ta-te-kn-ml",
        packed_bytes: 38_749_394,
        bytes: 43_324_246,
        sha256: "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853",
        languages: &[
            Language {
                code: "ta",
                in_pack: "ta",
                name: "Tamil",
            },
            Language {
                code: "te",
                in_pack: "te",
                name: "Telugu",
            },
            Language {
                code: "kn",
                in_pack: "kn",
                name: "Kannada",
            },
            Language {
                code: "ml",
                in_pack: "ml",
                name: "Malayalam",
            },
        ],
    },
    Pack {
        name: "tg",
        packed_bytes: 36_742_394,
        bytes: 41_182_427,
        sha256: "362f72d70df36b7c7dfeb78b440165d2c3035468dcb39eed0997aa371ebe2f69",
        languages: &[Language {
            code: "tg",
            in_pack: "tg",
            name: "Tajik",
        }],
    },
    Pack {
        name: "th-lo",
        packed_bytes: 36_804_870,
        bytes: 41_183_271,
        sha256: "0293cfe94a3a344c308365e348570427d6436f7bcc737da961d69eedc4c2b7d8",
        languages: &[
            Language {
                code: "th",
                in_pack: "th",
                name: "Thai",
            },
            Language {
                code: "lo",
                in_pack: "lo",
                name: "Lao",
            },
        ],
    },
    Pack {
        name: "tk",
        packed_bytes: 36_778_359,
        bytes: 41_178_490,
        sha256: "17c8a03f92f6a80f3d20536fea81b685b8fe801f7b2226c767cf0f27fb27c967",
        languages: &[Language {
            code: "tk",
            in_pack: "tk",
            name: "Turkmen",
        }],
    },
    Pack {
        name: "tr-az",
        packed_bytes: 31_313_496,
        bytes: 37_020_527,
        sha256: "8c24de3262e4615cb0734a32be7ebf9e48eaddf60d9a9bfd4f95d16bb0691a78",
        languages: &[
            Language {
                code: "tr",
                in_pack: "tr",
                name: "Turkish",
            },
            Language {
                code: "az",
                in_pack: "az",
                name: "Azerbaijani",
            },
        ],
    },
    Pack {
        name: "tt-ba",
        packed_bytes: 37_754_681,
        bytes: 42_248_672,
        sha256: "3417ec872ce7cd9fff0935534a01d788d05b66d5c3e1b6c84f2b46d020442052",
        languages: &[
            Language {
                code: "tt",
                in_pack: "tt",
                name: "Tatar",
            },
            Language {
                code: "ba",
                in_pack: "ba",
                name: "Bashkir",
            },
        ],
    },
    Pack {
        name: "uz",
        packed_bytes: 34_192_838,
        bytes: 39_151_265,
        sha256: "28593eb4d94907077162a508c3953913e25ee1ae7e1c49888812e86e4a955546",
        languages: &[Language {
            code: "uz",
            in_pack: "uz-Latn",
            name: "Uzbek",
        }],
    },
    Pack {
        name: "vi",
        packed_bytes: 36_794_068,
        bytes: 41_179_177,
        sha256: "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe",
        languages: &[Language {
            code: "vi",
            in_pack: "vi",
            name: "Vietnamese",
        }],
    },
    Pack {
        name: "yue",
        packed_bytes: 39_728_127,
        bytes: 44_359_429,
        sha256: "8e7cce5aed5c546930259bb7f0eb5073b72194c2a403775b5b30e00c32fec29e",
        languages: &[Language {
            code: "yue",
            in_pack: "yue",
            name: "Cantonese",
        }],
    },
    Pack {
        name: "zh",
        packed_bytes: 37_248_428,
        bytes: 49_852_403,
        sha256: "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59",
        languages: &[Language {
            code: "zh",
            in_pack: "zh-Hans",
            name: "Chinese",
        }],
    },
];
