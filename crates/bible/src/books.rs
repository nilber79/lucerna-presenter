//! The books of the Bible: their codes, names and short forms.

/// One of the 66 books: its three-letter code (as USFM has it), the code
/// OSIS files have, its English name and the short forms people type.
pub(crate) struct Known {
    pub code: &'static str,
    pub osis: &'static str,
    pub name: &'static str,
    pub short: &'static [&'static str],
}

macro_rules! books {
    ($($code:literal $osis:literal $name:literal [$($short:literal)*])*) => {
        &[$(Known { code: $code, osis: $osis, name: $name, short: &[$($short),*] }),*]
    };
}

/// In their usual order, so a book's place + 1 is its number.
pub(crate) const KNOWN: &[Known] = books! {
    "GEN" "Gen" "Genesis" ["ge" "gn"]
    "EXO" "Exod" "Exodus" ["ex"]
    "LEV" "Lev" "Leviticus" ["lv"]
    "NUM" "Num" "Numbers" ["nu" "nm" "nb"]
    "DEU" "Deut" "Deuteronomy" ["dt" "de"]
    "JOS" "Josh" "Joshua" ["js" "jsh"]
    "JDG" "Judg" "Judges" ["jg" "jdgs"]
    "RUT" "Ruth" "Ruth" ["ru" "rth"]
    "1SA" "1Sam" "1 Samuel" ["1s" "1sm"]
    "2SA" "2Sam" "2 Samuel" ["2s" "2sm"]
    "1KI" "1Kgs" "1 Kings" ["1k" "1kin"]
    "2KI" "2Kgs" "2 Kings" ["2k" "2kin"]
    "1CH" "1Chr" "1 Chronicles" ["1chron"]
    "2CH" "2Chr" "2 Chronicles" ["2chron"]
    "EZR" "Ezra" "Ezra" []
    "NEH" "Neh" "Nehemiah" ["ne"]
    "EST" "Esth" "Esther" ["es"]
    "JOB" "Job" "Job" ["jb"]
    "PSA" "Ps" "Psalms" ["psalm" "psm" "pss"]
    "PRO" "Prov" "Proverbs" ["pr" "prv"]
    "ECC" "Eccl" "Ecclesiastes" ["ec" "qoh"]
    "SNG" "Song" "Song of Solomon" ["songofsongs" "sos" "canticles" "so" "ss"]
    "ISA" "Isa" "Isaiah" ["is"]
    "JER" "Jer" "Jeremiah" ["je" "jr"]
    "LAM" "Lam" "Lamentations" ["la"]
    "EZK" "Ezek" "Ezekiel" ["eze"]
    "DAN" "Dan" "Daniel" ["da" "dn"]
    "HOS" "Hos" "Hosea" ["ho"]
    "JOL" "Joel" "Joel" ["jl"]
    "AMO" "Amos" "Amos" ["am"]
    "OBA" "Obad" "Obadiah" ["ob"]
    "JON" "Jonah" "Jonah" ["jnh"]
    "MIC" "Mic" "Micah" ["mi"]
    "NAM" "Nah" "Nahum" ["na"]
    "HAB" "Hab" "Habakkuk" ["hb"]
    "ZEP" "Zeph" "Zephaniah" ["zp"]
    "HAG" "Hag" "Haggai" ["hg"]
    "ZEC" "Zech" "Zechariah" ["zc"]
    "MAL" "Mal" "Malachi" ["ml"]
    "MAT" "Matt" "Matthew" ["mt" "ma"]
    "MRK" "Mark" "Mark" ["mk" "mr"]
    "LUK" "Luke" "Luke" ["lk" "lu"]
    "JHN" "John" "John" ["jn" "jo" "j"]
    "ACT" "Acts" "Acts" ["ac"]
    "ROM" "Rom" "Romans" ["ro" "rm"]
    "1CO" "1Cor" "1 Corinthians" ["1c"]
    "2CO" "2Cor" "2 Corinthians" ["2c"]
    "GAL" "Gal" "Galatians" ["ga"]
    "EPH" "Eph" "Ephesians" ["ep"]
    "PHP" "Phil" "Philippians" ["ph" "pp" "phlp"]
    "COL" "Col" "Colossians" ["co"]
    "1TH" "1Thess" "1 Thessalonians" []
    "2TH" "2Thess" "2 Thessalonians" []
    "1TI" "1Tim" "1 Timothy" ["1t" "1tm"]
    "2TI" "2Tim" "2 Timothy" ["2t" "2tm"]
    "TIT" "Titus" "Titus" ["ti"]
    "PHM" "Phlm" "Philemon" ["pm" "philem"]
    "HEB" "Heb" "Hebrews" ["he"]
    "JAS" "Jas" "James" ["jam" "ja" "jm"]
    "1PE" "1Pet" "1 Peter" ["1p" "1pt"]
    "2PE" "2Pet" "2 Peter" ["2p" "2pt"]
    "1JN" "1John" "1 John" ["1j" "1jo"]
    "2JN" "2John" "2 John" ["2j" "2jo"]
    "3JN" "3John" "3 John" ["3j" "3jo"]
    "JUD" "Jude" "Jude" ["jd"]
    "REV" "Rev" "Revelation" ["re" "rv" "revelations"]
};

/// A name with nothing but small letters and digits, accents taken off,
/// so "1. Mose" is "1mose" and "Génesis" is "genesis".
pub(crate) fn plain(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter_map(|c| {
            Some(match c {
                'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                'ñ' => 'n',
                'ç' => 'c',
                c if c.is_alphanumeric() => c,
                _ => return None,
            })
        })
        .collect()
}

/// The place in [`KNOWN`] of the book with this code or name.
pub(crate) fn known(name: &str) -> Option<usize> {
    let name = plain(name);
    KNOWN.iter().position(|k| {
        [k.code, k.osis, k.name]
            .iter()
            .chain(k.short)
            .any(|n| plain(n) == name)
    })
}
