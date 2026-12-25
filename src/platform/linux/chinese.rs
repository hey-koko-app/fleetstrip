//! The names of places in Simplified Chinese written in Traditional
//! characters, as in Taiwan, and back: 东京 as 東京. By OpenCC's dictionaries,
//! but for the few names they have otherwise.

use ferrous_opencc::OpenCC;
use ferrous_opencc::config::BuiltinConfig;

/// Names, or parts of them, that the dictionaries would write wrongly, in
/// Simplified and in Traditional Chinese.
const NAMES: [(&str, &str); 18] = [
    ("沈北", "瀋北"),
    ("云城", "雲城"),
    ("资溪", "資溪"),
    ("岳池", "岳池"),
    ("岳西", "岳西"),
    ("岳塘", "岳塘"),
    ("岳普湖", "岳普湖"),
    ("石拐", "石拐"),
    ("凌河", "凌河"),
    ("澄江", "澄江"),
    ("后海", "后海"),
    ("乾安", "乾安"),
    ("乾县", "乾縣"),
    ("浚县", "濬縣"),
    ("慈溪", "慈谿"),
    ("兰溪", "蘭谿"),
    ("竹溪", "竹谿"),
    ("辰溪", "辰谿"),
];

/// `text` in Traditional characters, or else in Simplified ones. What both
/// write alike, and what is not Chinese, stays as it is.
pub fn written(text: &str, traditional: bool) -> Option<String> {
    let simplified = converted(text, false)?;
    if !traditional {
        return Some(simplified);
    }
    // Written so already, it stays: converted once more, 咸陽 would be 鹹陽.
    let text = if simplified == text { converted(text, true)? } else { text.into() };
    // 台北 rather than 臺北, as the rest of the program has it.
    Some(text.replace('臺', "台"))
}

fn converted(text: &str, traditional: bool) -> Option<String> {
    for name in NAMES {
        let to = if traditional { name.1 } else { name.0 };
        if let Some((before, after)) = text.split_once(name.0).or_else(|| text.split_once(name.1)) {
            return Some(converted(before, traditional)? + to + &converted(after, traditional)?);
        }
    }
    // Read each time: it takes a few milliseconds, before a question to the network.
    let opencc = OpenCC::from_config(if traditional { BuiltinConfig::S2tw } else { BuiltinConfig::T2s }).ok()?;
    Some(opencc.convert(text))
}

#[cfg(test)]
mod tests {
    /// Cities, districts and countries, in both.
    const PLACES: &str = "\
        东京 東京|台湾 台灣|台北 台北|台中 台中|云林 雲林|花莲 花蓮|嘉义 嘉義|桃园 桃園|斗六 斗六|基隆 基隆|新竹 新竹|澎湖 澎湖|\
        香港 香港|澳门 澳門|上海 上海|广州 廣州|重庆 重慶|天津 天津|沈阳 瀋陽|沈丘 沈丘|哈尔滨 哈爾濱|长春 長春|济南 濟南|青岛 青島|\
        郑州 鄭州|开封 開封|洛阳 洛陽|西安 西安|咸阳 咸陽|咸宁 咸寧|兰州 蘭州|银川 銀川|西宁 西寧|乌鲁木齐 烏魯木齊|拉萨 拉薩|\
        呼和浩特 呼和浩特|准格尔旗 準格爾旗|乌拉特后旗 烏拉特後旗|太原 太原|石家庄 石家莊|海淀 海淀|丰台 豐台|后海 后海|\
        苏州 蘇州|无锡 無錫|扬州 揚州|镇江 鎮江|余杭 餘杭|余姚 餘姚|宁波 寧波|温州 溫州|台州 台州|丽水 麗水|厦门 廈門|龙岩 龍巖|\
        松江 松江|岳阳 岳陽|长沙 長沙|钟祥 鍾祥|武汉 武漢|贵阳 貴陽|昆明 昆明|丽江 麗江|大理 大理|成都 成都|遂宁 遂寧|于都 于都|\
        范县 范縣|历城 歷城|姜堰 姜堰|玉林 玉林|郁南 鬱南|海南 海南|冲绳 沖繩|大阪 大阪|横滨 橫濱|神户 神戶|广岛 廣島|仙台 仙台|\
        首尔 首爾|釜山 釜山|曼谷 曼谷|胡志明市 胡志明市|河内 河內|吉隆坡 吉隆坡|新加坡 新加坡|马尼拉 馬尼拉|雅加达 雅加達|\
        伦敦 倫敦|巴黎 巴黎|柏林 柏林|罗马 羅馬|里昂 里昂|马德里 馬德里|里斯本 里斯本|苏黎世 蘇黎世|维也纳 維也納|布达佩斯 布達佩斯|\
        华沙 華沙|哥本哈根 哥本哈根|赫尔辛基 赫爾辛基|莫斯科 莫斯科|基辅 基輔|塔什干 塔什干|开罗 開羅|内罗毕 內羅畢|\
        纽约 紐約|华盛顿 華盛頓|芝加哥 芝加哥|旧金山 舊金山|洛杉矶 洛杉磯|西雅图 西雅圖|休斯敦 休斯敦|迈阿密 邁阿密|蒙特利尔 蒙特利爾|\
        里约热内卢 里約熱內盧|圣保罗 聖保羅|布宜诺斯艾利斯 布宜諾斯艾利斯|墨西哥城 墨西哥城|悉尼 悉尼|墨尔本 墨爾本|皇后镇 皇后鎮|\
        巴布亚新几内亚 巴布亞新幾內亞|佛罗里达 佛羅里達|千里达 千里達|沈河区 瀋河區|沈北新区 瀋北新區|腾冲 騰衝|谷城 穀城|阳谷 陽穀|\
        巨鹿 鉅鹿|仪征 儀徵|新余 新余|昆山 崑山|浚县 濬縣|乾安县 乾安縣|乾县 乾縣|慈溪市 慈谿市|云城区 雲城區|岳西县 岳西縣|南岳区 南嶽區|\
        凌河区 凌河區|澄江市 澄江市";

    #[test]
    fn places_are_written_either_way() {
        let written = |text: &str, traditional| super::written(text, traditional).unwrap();
        for (simplified, traditional) in PLACES.split('|').map(|p| p.split_once(' ').unwrap()) {
            assert_eq!(written(simplified, true), traditional);
            assert_eq!(written(traditional, false), simplified);
            // Written so already.
            assert_eq!((written(simplified, false).as_str(), written(traditional, true).as_str()), (simplified, traditional));
        }
        assert_eq!(written("東京 (Tokyo), 臺北", false), "东京 (Tokyo), 台北");
        assert_eq!((written("São Paulo", true), written("", true)), ("São Paulo".into(), String::new()));
    }
}
