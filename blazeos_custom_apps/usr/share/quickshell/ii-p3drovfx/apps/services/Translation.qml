pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import Quickshell.Io
import qs.modules.common

/**
 * Translation for standalone apps: the shell's tr() over the same locale files,
 * without the language scanner processes. en_US is the source language, so it
 * reads nothing (the shell avoids retaining the 1.26 MB en_US.json the same way).
 *
 * This is the only service apps/ provides; shared widgets that import qs.services
 * resolve here, and any other service name stays undefined instead of booting.
 */
Singleton {
    id: root

    readonly property string translationKeepSuffix: "/*keep*/"
    readonly property var bundledLanguages: ["de_DE", "en_US", "es_MX", "fr_FR", "he_HE", "id_ID", "it_IT", "ja_JP", "pt_BR", "ru_RU", "tr_TR", "uk_UA", "vi_VN", "zh_CN"]
    function resolveLanguage(rawCode) {
        const raw = String(rawCode ?? "").trim().replace("-", "_").split(".")[0];
        if (!raw || raw === "C" || raw === "POSIX")
            return "en_US";
        if (bundledLanguages.includes(raw))
            return raw;
        const prefix = raw.split("_")[0].toLowerCase();
        if (prefix === "en")
            return "en_US";
        if (prefix === "tr")
            return "tr_TR";
        return bundledLanguages.find(code => code.toLowerCase().startsWith(prefix + "_")) ?? "en_US";
    }
    readonly property string languageCode: {
        const configLang = Config.options?.language?.ui ?? "auto";
        if (configLang && configLang !== "auto")
            return root.resolveLanguage(configLang);
        const envLang = Quickshell.env("LC_ALL") || Quickshell.env("LC_MESSAGES") || Quickshell.env("LANG") || Qt.locale().name;
        return root.resolveLanguage(envLang);
    }
    readonly property bool isSource: root.languageCode === "en_US"
    property var translations: ({})

    FileView {
        path: root.isSource ? "" : Quickshell.shellPath(`translations/${root.languageCode}.json`)
        onLoaded: {
            try {
                root.translations = JSON.parse(text());
            } catch (e) {
                console.warn("[apps Translation] unreadable", root.languageCode, e);
            }
        }
    }

    function tr(text) {
        if (!text)
            return "";
        const key = text.toString();
        let translation = root.translations[key];
        if (!translation)
            return key;
        if (translation.endsWith(root.translationKeepSuffix))
            translation = translation.substring(0, translation.length - root.translationKeepSuffix.length).trim();
        return translation;
    }
}
