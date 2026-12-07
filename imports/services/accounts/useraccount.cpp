// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

#include "useraccount.h"
#include "accountsdbus.h"

#include <QDBusArgument>
#include <QFileInfo>

#include <crypt.h>
#include <string.h>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

// AccountsService uses 0 or -1 for times that are not set
QDateTime fromTimestamp(qint64 seconds)
{
    return seconds > 0 ? QDateTime::fromSecsSinceEpoch(seconds) : QDateTime();
}

QList<LoginHistoryEntry> parseLoginHistory(const QVariant &value)
{
    QList<LoginHistoryEntry> history;

    const auto argument = value.value<QDBusArgument>();
    if (argument.currentSignature() != "a(xxa{sv})"_L1)
        return history;

    argument.beginArray();
    while (!argument.atEnd()) {
        qint64 loginTime = 0;
        qint64 logoutTime = 0;
        QVariantMap details;
        argument.beginStructure();
        argument >> loginTime >> logoutTime >> details;
        argument.endStructure();
        history.append({fromTimestamp(loginTime), fromTimestamp(logoutTime),
                        details.value(u"type"_s).toString()});
    }
    argument.endArray();

    return history;
}

} // namespace

UserAccount::UserAccount(const QDBusConnection &bus, const QString &path, QObject *parent)
    : QObject(parent)
    , m_bus(bus)
    , m_path(path)
{
    m_bus.connect(AccountsDBus::service, m_path, AccountsDBus::userInterface, u"Changed"_s, this,
                  SLOT(handleChanged()));
    refresh();
}

bool UserAccount::isLoaded() const
{
    return m_loaded;
}

QString UserAccount::userName() const
{
    return m_properties.value(u"UserName"_s).toString();
}

QString UserAccount::realName() const
{
    return m_properties.value(u"RealName"_s).toString();
}

QString UserAccount::homeDirectory() const
{
    return m_properties.value(u"HomeDirectory"_s).toString();
}

QString UserAccount::shell() const
{
    return m_properties.value(u"Shell"_s).toString();
}

QString UserAccount::email() const
{
    return m_properties.value(u"Email"_s).toString();
}

QString UserAccount::language() const
{
    return m_properties.value(u"Language"_s).toString();
}

QStringList UserAccount::languages() const
{
    return m_properties.value(u"Languages"_s).toStringList();
}

QString UserAccount::session() const
{
    return m_properties.value(u"Session"_s).toString();
}

QString UserAccount::sessionType() const
{
    return m_properties.value(u"SessionType"_s).toString();
}

QString UserAccount::xSession() const
{
    return m_properties.value(u"XSession"_s).toString();
}

QString UserAccount::location() const
{
    return m_properties.value(u"Location"_s).toString();
}

qint64 UserAccount::loginFrequency() const
{
    return m_properties.value(u"LoginFrequency"_s).toLongLong();
}

QString UserAccount::iconFile() const
{
    return m_properties.value(u"IconFile"_s).toString();
}

bool UserAccount::saved() const
{
    return m_properties.value(u"Saved"_s).toBool();
}

bool UserAccount::locked() const
{
    return m_properties.value(u"Locked"_s).toBool();
}

QString UserAccount::passwordHint() const
{
    return m_properties.value(u"PasswordHint"_s).toString();
}

bool UserAccount::automaticLogin() const
{
    return m_properties.value(u"AutomaticLogin"_s).toBool();
}

bool UserAccount::systemAccount() const
{
    return m_properties.value(u"SystemAccount"_s).toBool();
}

bool UserAccount::localAccount() const
{
    return m_properties.value(u"LocalAccount"_s).toBool();
}

bool UserAccount::usesHomed() const
{
    return m_properties.value(u"UsesHomed"_s).toBool();
}

qint64 UserAccount::userId() const
{
    // Not 0, which is root, while the account is loading
    return m_properties.value(u"Uid"_s, -1).toLongLong();
}

UserAccount::AccountType UserAccount::accountType() const
{
    return static_cast<AccountType>(m_properties.value(u"AccountType"_s).toInt());
}

UserAccount::PasswordMode UserAccount::passwordMode() const
{
    return static_cast<PasswordMode>(m_properties.value(u"PasswordMode"_s).toInt());
}

QDateTime UserAccount::loginTime() const
{
    return fromTimestamp(m_properties.value(u"LoginTime"_s).toLongLong());
}

QString UserAccount::displayName() const
{
    const QString name = realName();
    return name.isEmpty() ? userName() : name;
}

QUrl UserAccount::iconSource() const
{
    return m_iconSource;
}

void UserAccount::setUserName(const QString &userName)
{
    invoke(u"SetUserName"_s, {userName});
}

void UserAccount::setRealName(const QString &realName)
{
    invoke(u"SetRealName"_s, {realName});
}

void UserAccount::setEmail(const QString &email)
{
    invoke(u"SetEmail"_s, {email});
}

void UserAccount::setLanguage(const QString &language)
{
    invoke(u"SetLanguage"_s, {language});
}

void UserAccount::setLanguages(const QStringList &languages)
{
    invoke(u"SetLanguages"_s, {languages});
}

void UserAccount::setSession(const QString &session)
{
    invoke(u"SetSession"_s, {session});
}

void UserAccount::setSessionType(const QString &sessionType)
{
    invoke(u"SetSessionType"_s, {sessionType});
}

void UserAccount::setXSession(const QString &xSession)
{
    invoke(u"SetXSession"_s, {xSession});
}

void UserAccount::setLocation(const QString &location)
{
    invoke(u"SetLocation"_s, {location});
}

void UserAccount::setHomeDirectory(const QString &homeDirectory)
{
    invoke(u"SetHomeDirectory"_s, {homeDirectory});
}

void UserAccount::setShell(const QString &shell)
{
    invoke(u"SetShell"_s, {shell});
}

void UserAccount::setIconFile(const QString &fileName)
{
    invoke(u"SetIconFile"_s, {fileName});
}

void UserAccount::setLocked(bool locked)
{
    invoke(u"SetLocked"_s, {locked});
}

void UserAccount::setAccountType(AccountType accountType)
{
    invoke(u"SetAccountType"_s, {static_cast<int>(accountType)});
}

void UserAccount::setPasswordMode(PasswordMode mode)
{
    invoke(u"SetPasswordMode"_s, {static_cast<int>(mode)});
}

void UserAccount::setPasswordHint(const QString &hint)
{
    invoke(u"SetPasswordHint"_s, {hint});
}

void UserAccount::setAutomaticLogin(bool enabled)
{
    invoke(u"SetAutomaticLogin"_s, {enabled});
}

void UserAccount::setPassword(const QString &password, const QString &hint)
{
    // A null prefix and no random bytes select the strongest method and a random salt
    char salt[CRYPT_GENSALT_OUTPUT_SIZE];
    auto data = std::make_unique<crypt_data>();
    QByteArray clear = password.toUtf8();
    const char *hash = nullptr;
    if (crypt_gensalt_rn(nullptr, 0, nullptr, 0, salt, sizeof(salt)))
        hash = crypt_r(clear.constData(), salt, data.get());

    // crypt_r() reports failures with a null pointer or a string starting with '*'
    const QString hashed = hash && hash[0] != '*' ? QString::fromLatin1(hash) : QString();

    explicit_bzero(clear.data(), clear.size());
    explicit_bzero(data.get(), sizeof(crypt_data));

    if (hashed.isEmpty()) {
        Q_EMIT requestFailed(u"SetPassword"_s, u"org.freedesktop.Accounts.Error.Failed"_s,
                             u"Could not hash the password"_s);
        return;
    }

    invoke(u"SetPassword"_s, {hashed, hint});
}

QList<LoginHistoryEntry> UserAccount::loginHistory() const
{
    return m_loginHistory;
}

ExpirationPolicy UserAccount::expirationPolicy() const
{
    return m_expirationPolicy;
}

void UserAccount::loadExpirationPolicy()
{
    const QString method = u"GetPasswordExpirationPolicy"_s;
    AccountsDBus::call(
        m_bus, m_path, AccountsDBus::userInterface, method, {}, this,
        [this, method](const QDBusMessage &reply) {
            if (reply.type() == QDBusMessage::ErrorMessage) {
                Q_EMIT requestFailed(method, reply.errorName(), reply.errorMessage());
                return;
            }

            const QVariantList values = reply.arguments();
            const ExpirationPolicy policy{true,
                                          fromTimestamp(values.value(0).toLongLong()),
                                          fromTimestamp(values.value(1).toLongLong()),
                                          values.value(2).toLongLong(),
                                          values.value(3).toLongLong(),
                                          values.value(4).toLongLong(),
                                          values.value(5).toLongLong()};
            if (std::exchange(m_expirationPolicy, policy) != policy)
                Q_EMIT expirationPolicyChanged();
        });
}

void UserAccount::setPasswordExpirationPolicy(qint64 minDaysBetweenChanges,
                                              qint64 maxDaysBetweenChanges, qint64 daysToWarn,
                                              qint64 daysAfterExpirationUntilLock)
{
    invoke(u"SetPasswordExpirationPolicy"_s,
           {minDaysBetweenChanges, maxDaysBetweenChanges, daysToWarn,
            daysAfterExpirationUntilLock});
}

void UserAccount::setAccountExpiration(const QDateTime &expiration)
{
    const qint64 seconds = expiration.isValid() ? expiration.toSecsSinceEpoch() : -1;
    invoke(u"SetUserExpirationPolicy"_s, {seconds});
}

void UserAccount::refresh()
{
    AccountsDBus::call(m_bus, m_path, AccountsDBus::propertiesInterface, u"GetAll"_s,
                       {AccountsDBus::userInterface}, this, [this](const QDBusMessage &reply) {
                           if (reply.type() == QDBusMessage::ErrorMessage) {
                               Q_EMIT requestFailed(u"GetAll"_s, reply.errorName(),
                                                    reply.errorMessage());
                               return;
                           }
                           apply(qdbus_cast<QVariantMap>(reply.arguments().value(0)));
                       });
}

void UserAccount::handleChanged()
{
    refresh();
}

void UserAccount::apply(QVariantMap properties)
{
    struct Property
    {
        QString key;
        void (UserAccount::*changed)();
    };
    static const Property table[] = {
        {u"UserName"_s, &UserAccount::userNameChanged},
        {u"RealName"_s, &UserAccount::realNameChanged},
        {u"HomeDirectory"_s, &UserAccount::homeDirectoryChanged},
        {u"Shell"_s, &UserAccount::shellChanged},
        {u"Email"_s, &UserAccount::emailChanged},
        {u"Language"_s, &UserAccount::languageChanged},
        {u"Languages"_s, &UserAccount::languagesChanged},
        {u"Session"_s, &UserAccount::sessionChanged},
        {u"SessionType"_s, &UserAccount::sessionTypeChanged},
        {u"XSession"_s, &UserAccount::xSessionChanged},
        {u"Location"_s, &UserAccount::locationChanged},
        {u"LoginFrequency"_s, &UserAccount::loginFrequencyChanged},
        {u"IconFile"_s, &UserAccount::iconFileChanged},
        {u"Saved"_s, &UserAccount::savedChanged},
        {u"Locked"_s, &UserAccount::lockedChanged},
        {u"PasswordHint"_s, &UserAccount::passwordHintChanged},
        {u"AutomaticLogin"_s, &UserAccount::automaticLoginChanged},
        {u"SystemAccount"_s, &UserAccount::systemAccountChanged},
        {u"LocalAccount"_s, &UserAccount::localAccountChanged},
        {u"UsesHomed"_s, &UserAccount::usesHomedChanged},
        {u"Uid"_s, &UserAccount::userIdChanged},
        {u"AccountType"_s, &UserAccount::accountTypeChanged},
        {u"PasswordMode"_s, &UserAccount::passwordModeChanged},
        {u"LoginTime"_s, &UserAccount::loginTimeChanged},
    };

    // Kept apart, because QDBusArgument values cannot be compared
    const auto history = parseLoginHistory(properties.take(u"LoginHistory"_s));
    const bool historyChanged = std::exchange(m_loginHistory, history) != history;

    const QVariantMap previous = std::exchange(m_properties, properties);
    const QUrl previousIconSource = std::exchange(m_iconSource, findIconSource());
    const bool wasLoaded = std::exchange(m_loaded, true);

    for (const Property &property : table) {
        if (previous.value(property.key) != m_properties.value(property.key))
            Q_EMIT(this->*property.changed)();
    }

    if (previous.value(u"UserName"_s) != m_properties.value(u"UserName"_s)
        || previous.value(u"RealName"_s) != m_properties.value(u"RealName"_s))
        Q_EMIT displayNameChanged();
    if (historyChanged)
        Q_EMIT loginHistoryChanged();
    if (previousIconSource != m_iconSource)
        Q_EMIT iconSourceChanged();
    if (!wasLoaded)
        Q_EMIT loadedChanged();
}

void UserAccount::invoke(const QString &method, const QVariantList &arguments)
{
    AccountsDBus::call(m_bus, m_path, AccountsDBus::userInterface, method, arguments, this,
                       [this, method](const QDBusMessage &reply) {
                           if (reply.type() == QDBusMessage::ErrorMessage)
                               Q_EMIT requestFailed(method, reply.errorName(),
                                                    reply.errorMessage());
                       });
}

QUrl UserAccount::findIconSource() const
{
    // The daemon may report a file that does not exist
    const QFileInfo info(iconFile());
    if (iconFile().isEmpty() || !info.isFile() || !info.isReadable())
        return QUrl();

    // A new picture is saved under the same name, the query makes Image reload it
    QUrl url = QUrl::fromLocalFile(info.absoluteFilePath());
    url.setQuery(QString::number(info.lastModified().toMSecsSinceEpoch()));
    return url;
}
