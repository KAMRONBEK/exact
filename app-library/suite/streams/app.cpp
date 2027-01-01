/* Typed C++20 suite program for `streams` (LLP 1279 step 6d). */
#include "exact_types.hpp"

struct StreamsApp {
    std::optional<exact::Stream<Price>> feed;

    exact::Task<void> prices(exact::Stream<Price> out) {
        co_await out.send(Price{ 10.0, "USD" });
        co_await exact::sleep(5u);
        co_await out.send(Price{ 20.0, "USD" });
        co_await out.send(Price{ 30.0, "USD" });
        /* The feed stays open, as a live one does. */
        feed = std::move(out);
    }

    exact::Task<void> ticks(exact::EveryStream<double> out) {
        for (int n = 1; n <= 5; n++) {
            co_await out.send(static_cast<double>(n));
        }
        out.close();
    }

    exact::Task<void> countTo(std::string id, exact::EveryStream<double> out) {
        for (size_t n = 1; n <= id.size() + 2u; n++) {
            co_await out.send(static_cast<double>(n));
        }
    }

    exact::Task<void> silent(exact::Stream<double> out) {
        (void)out;
        co_return;
    }

    exact::Task<void> tableStream(exact::Stream<exact::Table<Row>> out) {
        exact::TableBuilder<Row> b1(1u);
        b1.push(Row{ 1.0, "alpha" });
        co_await out.send(co_await b1.finish());
        co_await exact::sleep(5u);
        exact::TableBuilder<Row> b2(2u);
        b2.push(Row{ 1.0, "alpha" });
        b2.push(Row{ 2.0, "beta" });
        co_await out.send(co_await b2.finish());
        out.close();
    }

    exact::Task<void> bytesStream(exact::Stream<exact::Bytes> out) {
        co_await out.send(exact::Bytes("first"));
        co_await exact::sleep(5u);
        co_await out.send(exact::Bytes("stream-bytes-ok"));
        out.close();
    }
};

EXACT_EXPORT(StreamsApp, prices, ticks, tableStream, bytesStream, countTo, silent);
