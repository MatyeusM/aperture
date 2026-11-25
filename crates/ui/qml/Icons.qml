pragma Singleton
import QtQuick

// Curated MDI set. Only names committed under assets/icons/mdi exist.
QtObject {
    readonly property string base: "qrc:/assets/icons/mdi/"

    function url(name) {
        if (!name)
            return "";
        return base + name + ".svg";
    }

    // File rows use the outline variants where the curated set has them.
    // Toolbar buttons and tabs keep their filled symbols.
    function outline(name) {
        var variants = {
            "folder": "folder-outline",
            "file": "file-outline",
            "file-image": "file-image-outline",
            "file-video": "file-video-outline",
            "file-music": "file-music-outline",
            "file-document": "file-document-outline",
            "file-code": "file-code-outline",
            "zip-box": "zip-box-outline",
            "application": "application-outline",
            "image": "image-multiple-outline"
        };
        return variants[name] || name;
    }
}
