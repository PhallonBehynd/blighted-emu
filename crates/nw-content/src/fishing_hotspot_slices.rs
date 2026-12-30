// SPDX-License-Identifier: AGPL-3.0-or-later
//! The hotspot that each hotspot slice of the level holds. The files are named by a number of
//! their own (`fishing_hotspot_rare_1548518598`), not by the row they name: the row is the id in
//! the slice's `FishingHotspotComponent` (`Hotspot_Rare_84`). Read from the 87 slices that the
//! open world of build 25810808 places; four of them have the gatherable of another kind.

/// (the file's stem after `fishing_hotspot_`, the hotspot row, the gatherable of its states).
pub const HOTSPOT_SLICES: [(&str, &str, &str); 87] = [
    (
        "broad_1472386885",
        "Hotspot_Broad_21",
        "FishingHotspot_Broad",
    ),
    (
        "broad_1712606390",
        "Hotspot_Broad_14",
        "FishingHotspot_Broad",
    ),
    ("broad_1960682147", "Hotspot_Broad_4", "FishingHotspot_Rare"),
    (
        "broad_2004373727",
        "Hotspot_Broad_27",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2080210491",
        "Hotspot_Broad_2",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2196707776",
        "Hotspot_Broad_5",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2324691391",
        "Hotspot_Broad_25",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2357423410",
        "Hotspot_Broad_20",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2389167326",
        "Hotspot_Secret_87",
        "FishingHotspot_Secret",
    ),
    (
        "broad_2394246954",
        "Hotspot_Broad_82",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2419815226",
        "Hotspot_Broad_15",
        "FishingHotspot_Broad",
    ),
    ("broad_256075551", "Hotspot_Broad_9", "FishingHotspot_Broad"),
    (
        "broad_2659985363",
        "Hotspot_Broad_8",
        "FishingHotspot_Broad",
    ),
    (
        "broad_2819888086",
        "Hotspot_Broad_18",
        "FishingHotspot_Broad",
    ),
    (
        "broad_282293184",
        "Hotspot_Broad_26",
        "FishingHotspot_Broad",
    ),
    (
        "broad_287951831",
        "Hotspot_Broad_16",
        "FishingHotspot_Broad",
    ),
    (
        "broad_3198536585",
        "Hotspot_Broad_11",
        "FishingHotspot_Broad",
    ),
    ("broad_3357864727", "Hotspot_Broad_7", "FishingHotspot_Rare"),
    (
        "broad_3403569777",
        "Hotspot_Broad_17",
        "FishingHotspot_Broad",
    ),
    (
        "broad_3494768677",
        "Hotspot_Broad_23",
        "FishingHotspot_Broad",
    ),
    (
        "broad_3524608025",
        "Hotspot_Broad_13",
        "FishingHotspot_Broad",
    ),
    (
        "broad_3809582866",
        "Hotspot_Broad_24",
        "FishingHotspot_Broad",
    ),
    (
        "broad_3816385964",
        "Hotspot_Broad_19",
        "FishingHotspot_Broad",
    ),
    (
        "broad_3859985786",
        "Hotspot_Broad_1",
        "FishingHotspot_Broad",
    ),
    (
        "broad_492769823",
        "Hotspot_Broad_10",
        "FishingHotspot_Broad",
    ),
    ("broad_610217923", "Hotspot_Broad_3", "FishingHotspot_Broad"),
    (
        "broad_620315126",
        "Hotspot_Broad_12",
        "FishingHotspot_Broad",
    ),
    (
        "broad_916911460",
        "Hotspot_Broad_81",
        "FishingHotspot_Broad",
    ),
    ("broad_94090605", "Hotspot_Broad_6", "FishingHotspot_Broad"),
    ("rare_1186557598", "Hotspot_Rare_84", "FishingHotspot_Rare"),
    ("rare_1187848932", "Hotspot_Rare_32", "FishingHotspot_Rare"),
    ("rare_1287279073", "Hotspot_Rare_28", "FishingHotspot_Rare"),
    ("rare_1289435298", "Hotspot_Rare_37", "FishingHotspot_Rare"),
    ("rare_1308409531", "Hotspot_Rare_83", "FishingHotspot_Rare"),
    ("rare_1548518598", "Hotspot_Rare_84", "FishingHotspot_Rare"),
    ("rare_1710253160", "Hotspot_Rare_34", "FishingHotspot_Rare"),
    ("rare_1828169160", "Hotspot_Rare_48", "FishingHotspot_Rare"),
    ("rare_2098757878", "Hotspot_Rare_50", "FishingHotspot_Rare"),
    ("rare_2216526381", "Hotspot_Rare_46", "FishingHotspot_Rare"),
    ("rare_2232225144", "Hotspot_Rare_41", "FishingHotspot_Rare"),
    (
        "rare_2721647062",
        "Hotspot_Secret_53",
        "FishingHotspot_Rare",
    ),
    ("rare_2781286681", "Hotspot_Rare_30", "FishingHotspot_Rare"),
    ("rare_3250163273", "Hotspot_Rare_31", "FishingHotspot_Rare"),
    ("rare_3470695054", "Hotspot_Rare_36", "FishingHotspot_Rare"),
    ("rare_3543943113", "Hotspot_Rare_42", "FishingHotspot_Rare"),
    ("rare_3851243691", "Hotspot_Rare_47", "FishingHotspot_Rare"),
    ("rare_4006117518", "Hotspot_Rare_40", "FishingHotspot_Rare"),
    ("rare_4016868307", "Hotspot_Rare_33", "FishingHotspot_Rare"),
    ("rare_4060079633", "Hotspot_Rare_52", "FishingHotspot_Rare"),
    ("rare_4077318369", "Hotspot_Rare_49", "FishingHotspot_Rare"),
    ("rare_4195780003", "Hotspot_Broad_22", "FishingHotspot_Rare"),
    ("rare_4275633594", "Hotspot_Rare_38", "FishingHotspot_Rare"),
    ("rare_57224832", "Hotspot_Rare_45", "FishingHotspot_Rare"),
    ("rare_589428900", "Hotspot_Rare_35", "FishingHotspot_Rare"),
    ("rare_606460377", "Hotspot_Rare_39", "FishingHotspot_Rare"),
    ("rare_788526591", "Hotspot_Rare_44", "FishingHotspot_Rare"),
    ("rare_82962655", "Hotspot_Rare_51", "FishingHotspot_Rare"),
    ("rare_912848935", "Hotspot_Rare_43", "FishingHotspot_Rare"),
    (
        "secret_1094693500",
        "Hotspot_Secret_64",
        "FishingHotspot_Secret",
    ),
    (
        "secret_1134679327",
        "Hotspot_Secret_75",
        "FishingHotspot_Secret",
    ),
    (
        "secret_1271761685",
        "Hotspot_Secret_65",
        "FishingHotspot_Secret",
    ),
    (
        "secret_1442296832",
        "Hotspot_Secret_72",
        "FishingHotspot_Secret",
    ),
    (
        "secret_1752855756",
        "Hotspot_Secret_71",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2056221907",
        "Hotspot_Secret_79",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2129539651",
        "Hotspot_Secret_80",
        "FishingHotspot_Secret",
    ),
    (
        "secret_224119361",
        "Hotspot_Secret_60",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2299571664",
        "Hotspot_Secret_55",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2458011894",
        "Hotspot_Secret_62",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2569609645",
        "Hotspot_Secret_77",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2609854113",
        "Hotspot_Secret_76",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2617964976",
        "Hotspot_Secret_54",
        "FishingHotspot_Secret",
    ),
    (
        "secret_276071771",
        "Hotspot_Secret_66",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2774359943",
        "Hotspot_Secret_59",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2937030714",
        "Hotspot_Secret_61",
        "FishingHotspot_Secret",
    ),
    (
        "secret_2943617422",
        "Hotspot_Secret_74",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3050672527",
        "Hotspot_Secret_56",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3187312677",
        "Hotspot_Secret_69",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3392026295",
        "Hotspot_Secret_70",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3434070729",
        "Hotspot_Secret_67",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3448043083",
        "Hotspot_Secret_58",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3638245032",
        "Hotspot_Secret_78",
        "FishingHotspot_Secret",
    ),
    (
        "secret_3785106067",
        "Hotspot_Secret_73",
        "FishingHotspot_Secret",
    ),
    (
        "secret_391235456",
        "Hotspot_Secret_57",
        "FishingHotspot_Secret",
    ),
    (
        "secret_4007783605",
        "Hotspot_Secret_63",
        "FishingHotspot_Secret",
    ),
    (
        "secret_531548766",
        "Hotspot_Secret_68",
        "FishingHotspot_Secret",
    ),
    (
        "secret_947417879",
        "Hotspot_Secret_85",
        "FishingHotspot_Secret",
    ),
    (
        "secret_99988443",
        "Hotspot_Secret_86",
        "FishingHotspot_Secret",
    ),
];
