import QtQuick
import Quickshell
import Quickshell.Io
import qs.modules.common
import qs.modules.common.functions

// From https://github.com/caelestia-dots/shell with modifications.
// License: GPLv3

StyledImage {
    id: root
    required property var fileModelData
    asynchronous: !source.toString().startsWith("image://icon/")
    fillMode: Image.PreserveAspectFit

    source: {
        if (!fileModelData.fileIsDir)
            return Quickshell.hasThemeIcon("application-x-zerosize")
                ? Quickshell.iconPath("application-x-zerosize")
                : Quickshell.iconPath("text-x-generic");

        if ([Directories.documents, Directories.downloads, Directories.music, Directories.pictures, Directories.videos].some(dir => FileUtils.trimFileProtocol(dir) === fileModelData.filePath)) {
            const folderIcon = `folder-${fileModelData.fileName.toLowerCase()}`;
            if (Quickshell.hasThemeIcon(folderIcon))
                return Quickshell.iconPath(folderIcon);
        }

        return Quickshell.hasThemeIcon("inode-directory")
            ? Quickshell.iconPath("inode-directory")
            : Quickshell.iconPath("folder");
    }

    onStatusChanged: {
        if (status === Image.Error && Quickshell.hasThemeIcon("dialog-error"))
            source = Quickshell.iconPath("dialog-error");
    }

    Process {
        running: !fileModelData.fileIsDir
        command: ["file", "--mime", "-b", fileModelData.filePath]
        stdout: StdioCollector {
            onStreamFinished: {
                const mime = text.split(";")[0].replace("/", "-").trim();
                root.source = Images.validImageTypes.some(t => mime === `image-${t}`)
                    ? fileModelData.fileUrl
                    : (Quickshell.hasThemeIcon(mime) ? Quickshell.iconPath(mime) : Quickshell.iconPath("text-x-generic", "image-missing"));
            }
        }
    }
}
