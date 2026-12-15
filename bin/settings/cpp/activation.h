// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QtCore/qbytearray.h>
#include <QtCore/qstring.h>
#include <QtCore/qtenvironmentvariables.h>

// Qt takes the token from the environment when a window asks to be activated.
// qputenv locks the environment against Qt's other threads.
inline void
fluoSetActivationToken(const QString& token)
{
    qputenv("XDG_ACTIVATION_TOKEN", token.toUtf8());
}
