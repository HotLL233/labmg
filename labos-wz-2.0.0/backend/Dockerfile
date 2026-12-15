FROM maven:3.9-eclipse-temurin-21 AS build
WORKDIR /build
COPY . .
RUN mvn -B -ntp verify
FROM eclipse-temurin:21-jre
WORKDIR /app
RUN groupadd --gid 10001 labos && useradd --uid 10001 --gid 10001 --no-create-home labos     && mkdir -p runtime/uploads runtime/logs && chown -R 10001:10001 runtime
COPY --from=build --chown=10001:10001 /build/ruoyi-admin/target/ruoyi-admin.jar app.jar
USER 10001:10001
ENV JAVA_TOOL_OPTIONS="-Xms256m -Xmx1g"
EXPOSE 8080
ENTRYPOINT ["java", "-jar", "/app/app.jar", "--debug=false"]
