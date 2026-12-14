pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io
import qs.modules.common

Singleton {
    id: root

    property var translations: ({})
    property var generatedTranslations: ({})
    property var availableLanguages: ["de_DE", "en_US", "es_MX", "fr_FR", "he_HE", "id_ID", "it_IT", "ja_JP", "pt_BR", "ru_RU", "tr_TR", "uk_UA", "vi_VN", "zh_CN"]
    property var availableGeneratedLanguages: []
    property var allAvailableLanguages: {
        const combined = new Set([...root.availableLanguages, ...root.availableGeneratedLanguages]);
        return Array.from(combined).sort();
    }
    property bool isScanning: scanLanguagesProcess.running
    property bool isLoading: false
    property string translationKeepSuffix: "/*keep*/"
    property string translationsDir: Quickshell.shellPath("translations")
    property string generatedTranslationsDir: Directories.shellConfig + "/translations"
    // Source language (en_US) is an identity map except for one key; keeping it inline
    // avoids reading and retaining the 1.26 MB en_US.json dictionary in V4/FileView.
    readonly property var sourceOverrides: ({
        "A pass from a wallet app: the device's name set huge and cropped behind a scalloped seal and the battery.": "A pass from a wallet app: the device's name set huge and cropped behind a flower badge and the battery."
    })

    function resolveLanguage(rawCode, availableList) {
        const raw = String(rawCode ?? "").trim().replace("-", "_").split(".")[0];
        if (!raw || raw === "C" || raw === "POSIX")
            return "en_US";
        const avail = availableList && availableList.length > 0 ? availableList : root.availableLanguages;
        if (avail.includes(raw))
            return raw;
        const prefix = raw.split("_")[0].toLowerCase();
        if (prefix === "en")
            return "en_US";
        if (prefix === "tr" && avail.includes("tr_TR"))
            return "tr_TR";
        const matched = avail.find(code => code.toLowerCase().startsWith(prefix + "_"));
        return matched ?? raw;
    }

    property string languageCode: {
        const configLang = Config?.options?.language?.ui ?? "auto";
        if (configLang && configLang !== "auto")
            return root.resolveLanguage(configLang, root.allAvailableLanguages);
        const envLang = Quickshell.env("LC_ALL") || Quickshell.env("LC_MESSAGES") || Quickshell.env("LANG") || Qt.locale().name;
        return root.resolveLanguage(envLang, root.allAvailableLanguages);
    }

    Component.onCompleted: {
        translationFileView.languageCode = root.languageCode;
        translationFileView.reread();
    }

    TranslationScanner {
        id: scanLanguagesProcess
        translationsDir: root.translationsDir
        onLanguagesScanned: (languages) => {
            root.availableLanguages = [...languages];
            translationFileView.reread();
        }
    }

    TranslationScanner {
        id: scanGeneratedLanguagesProcess
        translationsDir: root.generatedTranslationsDir
        fallbackLanguages: []
        onLanguagesScanned: (languages) => {
            root.availableGeneratedLanguages = [...languages];
            generatedTranslationFileView.reread();
        }
    }

    onLanguageCodeChanged: {
        print("[Translation] Language changed to", root.languageCode);
        translationFileView.languageCode = root.languageCode;
        generatedTranslationFileView.languageCode = root.languageCode;
        translationFileView.reread();
        generatedTranslationFileView.reread();
    }

    TranslationReader {
        id: translationFileView
        translationsDir: root.translationsDir
        languageCode: root.languageCode
        onContentLoaded: (data) => {
            Qt.callLater(() => {
                root.translations = data;
                root.isLoading = false;
            });
        }
    }

    TranslationReader {
        id: generatedTranslationFileView
        translationsDir: root.generatedTranslationsDir
        languageCode: root.languageCode
        onContentLoaded: (data) => {
            Qt.callLater(() => {
                root.generatedTranslations = data;
                root.isLoading = false;
            });
        }
    }

    // A locale file generated at runtime (AiTranslation) joins the language list.
    function rescan() {
        scanLanguagesProcess.running = false;
        scanLanguagesProcess.running = true;
    }

    function tr(text) {
        // Special cases
        if (!text) return "";
        var key = text.toString();
        if (root.isLoading || (!root?.translations?.hasOwnProperty(key) && !root?.generatedTranslations?.hasOwnProperty(key)))
            return key;
        
        // Normal cases
        var translation = root.translations[key] || root.generatedTranslations[key] || key;
        // print(key, "-> [", root.translations[key], root.generatedTranslations[key], key, "] ->", translation);
        if (translation.endsWith(root.translationKeepSuffix)) {
            translation = translation.substring(0, translation.length - root.translationKeepSuffix.length).trim();
        }
        return translation;
    }

    component TranslationScanner: Process {
        id: translationScanner
        required property string translationsDir
        // Reported when the directory cannot be listed at all. The shell's own catalogue always
        // has English; a user override directory that does not exist yet has nothing.
        property var fallbackLanguages: ["en_US"]
        signal languagesScanned(var languages)

        // The standalone runtime exposes translations through a symlink.
        // Follow just the starting path and avoid one process per locale.
        command: ["find", "-H", translationScanner.translationsDir, "-name", "*.json", "-printf", "%f\n"]
        running: true

        stdout: StdioCollector {
            id: languagesCollector
            onStreamFinished: {
                const output = languagesCollector.text;
                const files = output.split('\n').filter(f => f.endsWith(".json")).map(f => f.slice(0, -5));
                translationScanner.languagesScanned(files);
            }
        }

        onExited: (exitCode, exitStatus) => {
            if (exitCode !== 0) {
                translationScanner.languagesScanned(translationScanner.fallbackLanguages);
            }
        }
    }

    component TranslationReader: FileView {
        id: translationReader
        required property string translationsDir
        property string languageCode: root.languageCode
        signal contentLoaded(var data)

        function reread() { // Proper reload in case the file was incorrect before
            translationReader.path = "";
            if (translationReader === translationFileView
                    && (translationReader.languageCode === "en_US" || translationReader.languageCode === "en")) {
                translationReader.contentLoaded(Object.assign({}, root.sourceOverrides));
                return;
            }
            const availableLanguages = translationReader === generatedTranslationFileView
                ? root.availableGeneratedLanguages
                : root.availableLanguages;
            if (!availableLanguages || !availableLanguages.includes(translationReader.languageCode)) {
                translationReader.contentLoaded({});
                return;
            }
            translationReader.path = `${translationReader.translationsDir}/${translationReader.languageCode}.json`;
            translationReader.reload();
        }
        path: ""

        onLoaded: {
            var textContent = "";
            try {
                textContent = text();
                var jsonData = JSON.parse(textContent);
                translationReader.contentLoaded(jsonData);
            } catch (e) {
                console.log("[Translation] Failed to load translations:", e);
                translationReader.contentLoaded({});
            } finally {
                textContent = "";
                // Clear path so FileView releases its QByteArray/QString file buffers immediately.
                translationReader.path = "";
            }
        }
        onLoadFailed: error => {
            translationReader.path = "";
            translationReader.contentLoaded({});
        }
    }
}
