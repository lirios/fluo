// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "brightness.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QDir>
#include <QFile>

#include <algorithm>
#include <cmath>

using namespace Qt::StringLiterals;

static const QString backlightPath = u"/sys/class/backlight"_s;

Brightness::Brightness(QObject *parent)
    : QObject(parent)
{
    refresh();
}

QStringList Brightness::devices() const
{
    return m_devices;
}

QString Brightness::device() const
{
    return m_device;
}

void Brightness::setDevice(const QString &device)
{
    if (m_device == device)
        return;

    m_device = device;
    Q_EMIT deviceChanged();
    Q_EMIT valueChanged();
}

bool Brightness::available() const
{
    return maximum() > 0;
}

int Brightness::maximum() const
{
    return maximumBrightness(m_device);
}

qreal Brightness::value() const
{
    return brightness(m_device);
}

void Brightness::setValue(qreal value)
{
    setBrightness(m_device, value);
}

qreal Brightness::brightness(const QString &device) const
{
    const auto it = m_data.constFind(device);
    if (it == m_data.cend() || it->maximum <= 0)
        return 0;
    return qreal(it->current) / it->maximum;
}

int Brightness::maximumBrightness(const QString &device) const
{
    return m_data.value(device).maximum;
}

void Brightness::setBrightness(const QString &device, qreal value)
{
    auto it = m_data.find(device);
    if (it == m_data.end() || it->maximum <= 0)
        return;

    // Zero turns some panels off completely
    const int raw = std::clamp(int(std::lround(value * it->maximum)), 1, it->maximum);

    QDBusMessage message = QDBusMessage::createMethodCall(
        u"org.freedesktop.login1"_s,
        u"/org/freedesktop/login1/session/auto"_s,
        u"org.freedesktop.login1.Session"_s, u"SetBrightness"_s);
    message << u"backlight"_s << device << quint32(raw);
    QDBusConnection::systemBus().asyncCall(message);

    if (it->current != raw) {
        it->current = raw;
        Q_EMIT brightnessChanged(device);
        if (device == m_device)
            Q_EMIT valueChanged();
    }
}

void Brightness::refresh()
{
    const QStringList names =
        QDir(backlightPath).entryList(QDir::Dirs | QDir::NoDotAndDotDot, QDir::Name);

    QHash<QString, Device> data;
    for (const QString &name : names) {
        const QString base = backlightPath + u'/' + name;
        Device d;
        d.maximum = readInt(base + u"/max_brightness"_s);
        d.current = readInt(base + u"/brightness"_s);
        data.insert(name, d);
    }

    const bool devicesDiffer = names != m_devices;
    m_devices = names;

    const QString oldDevice = m_device;
    if (!names.contains(m_device))
        m_device = names.value(0);

    QStringList changed;
    for (auto it = data.cbegin(); it != data.cend(); ++it) {
        const Device old = m_data.value(it.key());
        if (old.current != it->current || old.maximum != it->maximum)
            changed.append(it.key());
    }
    m_data = data;

    if (devicesDiffer)
        Q_EMIT devicesChanged();
    if (oldDevice != m_device)
        Q_EMIT deviceChanged();
    for (const QString &name : std::as_const(changed))
        Q_EMIT brightnessChanged(name);
    if (oldDevice != m_device || changed.contains(m_device))
        Q_EMIT valueChanged();
}

int Brightness::readInt(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return 0;
    return file.readAll().trimmed().toInt();
}
