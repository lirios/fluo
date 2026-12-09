// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include "powertypes.h"

#include <QDBusConnection>
#include <QObject>

#include <array>

// Capabilities and actions of org.freedesktop.login1. Every call is
// asynchronous so a slow or missing daemon never stalls the user interface.
class Login1Backend : public QObject
{
    Q_OBJECT

public:
    explicit Login1Backend(const QDBusConnection &bus, QObject *parent = nullptr);

    // Whether the daemon answered the last query
    bool isAvailable() const;
    bool can(PowerAction action) const;

    // Asks the daemon again, to be called when it comes back or policies change
    void refresh();
    // The daemon may ask the user to authenticate
    void trigger(PowerAction action);
    // Forget everything, the daemon is gone
    void reset();

Q_SIGNALS:
    void availableChanged();
    void canChanged(PowerAction action);
    void failed(PowerAction action, const QString &errorName, const QString &errorMessage);

private:
    void setAvailable(bool available);
    void setCan(PowerAction action, bool can);

    QDBusConnection m_bus;
    std::array<bool, PowerActionCount> m_can{};
    bool m_available = false;
};
