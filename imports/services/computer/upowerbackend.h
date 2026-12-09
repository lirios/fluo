// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QDBusConnection>
#include <QObject>
#include <QVariantMap>

// Power state of org.freedesktop.UPower: power source and lid
class UPowerBackend : public QObject
{
    Q_OBJECT

public:
    explicit UPowerBackend(const QDBusConnection &bus, QObject *parent = nullptr);

    // Whether the daemon answered the last query
    bool isAvailable() const;
    bool onBattery() const;
    bool lidPresent() const;
    bool lidClosed() const;

    void refresh();
    // Forget everything, the daemon is gone
    void reset();

Q_SIGNALS:
    void availableChanged();
    void onBatteryChanged();
    void lidPresentChanged();
    void lidClosedChanged();

private Q_SLOTS:
    void handlePropertiesChanged(const QString &interface, const QVariantMap &changed,
                                 const QStringList &invalidated);

private:
    void apply(const QVariantMap &properties);
    void setAvailable(bool available);

    QDBusConnection m_bus;
    bool m_available = false;
    bool m_onBattery = false;
    bool m_lidPresent = false;
    bool m_lidClosed = false;
};
