pragma Singleton
import QtQuick

// Path helpers. All file access stays in the Rust bridge; this only formats
// strings for `Image.source`, clipboard MIME data, and labels.
QtObject {
    function url(path) {
        if (!path)
            return "";
        var text = String(path);
        if (text.indexOf("file://") === 0)
            return text;
        text = text.replace(/%/g, "%25")
            .replace(/#/g, "%23")
            .replace(/\?/g, "%3F")
            .replace(/ /g, "%20");
        return "file://" + text;
    }

    function fromUri(uri) {
        var text = String(uri || "");
        if (text.indexOf("file://") === 0)
            text = text.slice(7);
        return decodeURIComponent(text);
    }

    function name(path) {
        var text = String(path || "").replace(/\/+$/, "");
        var at = text.lastIndexOf("/");
        return at < 0 ? text : text.slice(at + 1);
    }

    function stem(path) {
        var text = name(path);
        var at = text.lastIndexOf(".");
        return at > 0 ? text.slice(0, at) : text;
    }

    function parent(path) {
        var text = String(path || "").replace(/\/+$/, "");
        var at = text.lastIndexOf("/");
        if (at <= 0)
            return at === 0 ? "/" : "";
        return text.slice(0, at);
    }

    function uriList(paths) {
        var lines = [];
        for (var i = 0; i < paths.length; i++)
            lines.push(url(paths[i]));
        return lines.join("\r\n") + (lines.length ? "\r\n" : "");
    }
}
