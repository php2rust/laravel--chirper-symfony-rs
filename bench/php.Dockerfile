# The SQLite source of libsqlite3-sys 0.40.0, with the options of its build.rs.
FROM php:8.4-apache AS sqlite
COPY sqlite3.c sqlite3.h /s/
RUN gcc -O3 -fPIC -shared -Wl,-soname,libsqlite3.so.0 -o /libsqlite3.so.0 /s/sqlite3.c \
 -DSQLITE_CORE -DSQLITE_DEFAULT_FOREIGN_KEYS=1 -DSQLITE_ENABLE_API_ARMOR -DSQLITE_ENABLE_COLUMN_METADATA \
 -DSQLITE_ENABLE_DBSTAT_VTAB -DSQLITE_ENABLE_FTS3 -DSQLITE_ENABLE_FTS3_PARENTHESIS -DSQLITE_ENABLE_FTS5 \
 -DSQLITE_ENABLE_JSON1 -DSQLITE_ENABLE_LOAD_EXTENSION=1 -DSQLITE_ENABLE_RTREE -DSQLITE_ENABLE_STAT4 \
 -DSQLITE_SOUNDEX -DSQLITE_THREADSAFE=1 -DSQLITE_USE_URI -DHAVE_USLEEP=1 -DHAVE_ISNAN \
 -D_POSIX_THREAD_SAFE_FUNCTIONS -DHAVE_LOCALTIME_R -lm

FROM php:8.4-apache AS php
RUN docker-php-ext-install opcache \
 && a2enmod rewrite \
 && sed -ri 's!/var/www/html!/var/www/html/public!g' /etc/apache2/sites-available/*.conf \
 && mv "$PHP_INI_DIR/php.ini-production" "$PHP_INI_DIR/php.ini" \
 && printf 'opcache.enable=1\nopcache.validate_timestamps=0\nopcache.memory_consumption=128\n' > "$PHP_INI_DIR/conf.d/opcache-prod.ini"
WORKDIR /var/www/html
COPY . .
RUN rm -f sqlite3.c sqlite3.h
ARG SESSION_DRIVER=database
ENV APP_ENV=production APP_DEBUG=false LOG_CHANNEL=stderr SESSION_DRIVER=${SESSION_DRIVER}
RUN php artisan package:discover --ansi \
 && php artisan config:cache && php artisan route:cache && php artisan view:cache \
 && chown -R www-data:www-data storage bootstrap/cache database
EXPOSE 80

FROM php AS same
COPY --from=sqlite /libsqlite3.so.0 /usr/local/lib/libsqlite3.so.0
RUN ldconfig
RUN sed -i "s/'busy_timeout' => null/'busy_timeout' => 5000/; s/'journal_mode' => null/'journal_mode' => 'wal'/; s/'synchronous' => null/'synchronous' => 'normal'/" config/database.php \
 && php artisan config:cache && chown -R www-data:www-data storage bootstrap/cache database \
 && php -r 'exit(SQLite3::version()["versionString"] === "3.54.1" && (new PDO("sqlite::memory:"))->query("select sqlite_version()")->fetchColumn() === "3.54.1" ? 0 : 1);'
