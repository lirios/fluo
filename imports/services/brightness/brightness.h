// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#pragma once

#include <QHash>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QtQmlIntegration>

// Backlight devices and their brightness. Devices are the entries of
// /sys/class/backlight and brightness values are normalized between 0 and 1.
// Changes are written through logind, so no special permissions are needed.
// The kernel does not notify changes made by others: call refresh().
class Brightness : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    // Names of the available backlight devices
    Q_PROPERTY(QStringList devices READ devices NOTIFY devicesChanged FINAL)
    // Device used by available, maximum and value; the first one by default
    Q_PROPERTY(QString device READ device WRITE setDevice NOTIFY deviceChanged FINAL)
    Q_PROPERTY(bool available READ available NOTIFY deviceChanged FINAL)
    Q_PROPERTY(int maximum READ maximum NOTIFY deviceChanged FINAL)
    // Normalized brightness (0 to 1) of the current device
    Q_PROPERTY(qreal value READ value WRITE setValue NOTIFY valueChanged FINAL)

public:
    explicit Brightness(QObject *parent = nullptr);

    QStringList devices() const;
    QString device() const;
    void setDevice(const QString &device);
    bool available() const;
    int maximum() const;
    qreal value() const;
    void setValue(qreal value);

    // Normalized brightness of a device, 0 if unknown
    Q_INVOKABLE qreal brightness(const QString &device) const;
    // Raw maximum brightness of a device, 0 if unknown
    Q_INVOKABLE int maximumBrightness(const QString &device) const;
    Q_INVOKABLE void setBrightness(const QString &device, qreal value);
    // Read devices and brightness again from the system
    Q_INVOKABLE void refresh();

Q_SIGNALS:
    void devicesChanged();
    void deviceChanged();
    void valueChanged();
    void brightnessChanged(const QString &device);

private:
    struct Device
    {
        int maximum = 0;
        int current = 0;
    };

    static int readInt(const QString &path);

    QStringList m_devices;
    QString m_device;
    QHash<QString, Device> m_data;
};
