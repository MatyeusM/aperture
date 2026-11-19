#pragma once

#include <cstdio>
#include <QtGlobal>
#include <QMessageLogContext>
#include <QString>

// Startup-only diagnostics: QML runtime errors arrive as qWarning messages,
// so capture them while the scene is created and print them on failure.
inline QString *apertureMessageBuffer = nullptr;

inline void apertureMessageHandler(QtMsgType type, const QMessageLogContext &context, const QString &message)
{
    if (apertureMessageBuffer) {
        apertureMessageBuffer->append(QStringLiteral("[%1] %2 (%3:%4)\n")
                                          .arg(int(type))
                                          .arg(message)
                                          .arg(QString::fromUtf8(context.file ? context.file : ""))
                                          .arg(context.line));
    }
    // Qt Wayland emits this harmless warning when a text input loses focus
    // during a window focus change. Keep the startup log useful.
    const QString category = QString::fromUtf8(context.category ? context.category : "");
    if (category.startsWith(QStringLiteral("qt.qpa.wayland.textinput"))
        && message.contains(QStringLiteral("Trying to disable")))
        return;

    const QString formatted = qFormatLogMessage(type, context, message);
    fprintf(stderr, "%s\n", formatted.toUtf8().constData());
}

inline void apertureInstallMessageHandler(QString &buffer)
{
    apertureMessageBuffer = &buffer;
    qInstallMessageHandler(apertureMessageHandler);
}

inline void apertureClearMessageBuffer()
{
    apertureMessageBuffer = nullptr;
}
